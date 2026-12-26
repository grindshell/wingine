//! Sound a game works out as it plays: a kira sound that plays a queue of samples on the audio
//! thread, and the [`Stream`] by which the game adds to the queue and changes how it plays.
//!
//! The queue has no limit, and neither side waits for the other or has the audio thread allocate
//! or free. Each push is a [`Chunk`] of its own, which never changes once it's queued but to say
//! which comes after it, so the mixer walks from chunk to chunk as they come. The game's side
//! holds each until the mixer has moved on from it, and lets go of those it has in
//! [`Audio::advance`](crate::audio::Audio), so they're freed there.
//!
//! How much the mixer has played is kept where the game reads it as it is now, not as of the last
//! update, since how much is left is what a game goes by to push more. Without a sound device the
//! mixer renders in [`Audio::advance`](crate::audio::Audio), at game time, so what a game reads
//! is the same every run.

use std::{
    collections::VecDeque,
    convert::Infallible,
    fmt,
    sync::{
        Arc, Mutex, MutexGuard, OnceLock, PoisonError,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{Receiver, SyncSender, TrySendError, sync_channel},
    },
};

use kira::{
    Frame,
    info::Info,
    interpolate_frame,
    sound::{Sound, SoundData},
};

use super::{
    fader::{Fade, Fader},
    format_problem, frames, setting_problem,
};
use crate::{Error, Result};

/// How many changes may wait for the audio thread.
const FADES: usize = 256;

/// Frames of the stream the mixer works each of its own out from, where their rates differ.
const WINDOW: usize = 4;

/// How [`Audio::play_stream`](crate::audio::Audio::play_stream) plays a stream.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StreamSettings {
    /// Samples for each moment: 1, heard from both speakers alike, or 2, one for the left then
    /// one for the right.
    pub channels: u32,
    /// Linear volume: 1 is as pushed.
    pub volume: f32,
    /// Seconds it takes to fade in from silence: 0, by default, starts it at once.
    pub fade_in: f32,
    /// Whether it's music, so [`Audio::set_music_volume`](crate::audio::Audio::set_music_volume)
    /// sets its volume, rather than a sound effect.
    pub music: bool,
}

impl Default for StreamSettings {
    fn default() -> Self {
        Self {
            channels: 1,
            volume: 1.0,
            fade_in: 0.0,
            music: false,
        }
    }
}

/// A stream playing, as [`Audio::play_stream`](crate::audio::Audio::play_stream) started it, which
/// plays the samples the game [pushes](Stream::push), one push after another with no seam, and
/// silence whenever it has none.
///
/// It plays until it's [stopped](Stream::stop), or [finished](Stream::finish) and through what
/// was pushed. Once it's over, changing it does nothing. Dropping it finishes it, or stops it if
/// it's paused, since nothing could resume it.
#[must_use = "a stream that's dropped finishes"]
pub struct Stream {
    feed: Arc<Feed>,
    rate: u32,
    channels: u32,
    /// Frames pushed since it started.
    pushed: u64,
}

impl Stream {
    /// Starts a stream of `rate` samples a second for each of its channels, playing as `settings`
    /// say: the sound kira plays, and the game's halves of it.
    pub(super) fn start(
        rate: u32,
        settings: &StreamSettings,
    ) -> Result<(Self, Arc<Feed>, LiveStream)> {
        let problem = format_problem(rate, settings.channels)
            .or_else(|| setting_problem("volume", settings.volume))
            .or_else(|| setting_problem("fade_in", settings.fade_in));
        if let Some(problem) = problem {
            return Err(Error::PlayAudio(problem));
        }
        // The mixer starts at the end of a chunk of nothing, for the first pushed to follow.
        let chunk = Arc::new(Chunk::new(Box::default()));
        let shared = Arc::new(Shared::default());
        let (fades, received) = sync_channel(FADES);
        let feed = Arc::new(Feed {
            shared: Arc::clone(&shared),
            fades,
            chunks: Mutex::new(VecDeque::from([Arc::clone(&chunk)])),
            paused: AtomicBool::new(false),
            stopped: AtomicBool::new(false),
        });
        let live = LiveStream(Box::new(StreamSound {
            shared,
            fades: received,
            queue: Queue {
                chunk,
                at: 0,
                played: 0,
            },
            rate,
            phase: 0,
            window: [Frame::ZERO; WINDOW],
            drained: 0,
            fader: Fader::new(settings.volume.max(0.0), settings.fade_in),
        }));
        let stream = Self {
            feed: Arc::clone(&feed),
            rate,
            channels: settings.channels,
            pushed: 0,
        };
        Ok((stream, feed, live))
    }

    /// Queues `samples` to play after all those pushed before, each from -1 to 1, and, with 2
    /// channels, one for the left then one for the right. It takes any number of them, none too.
    /// Once the stream is over or finished, it does nothing.
    ///
    /// It's an error if there isn't one for each channel, or if one isn't a number.
    pub fn push(&mut self, samples: &[f32]) -> Result<()> {
        let frames: Box<[Frame]> = frames(samples, self.channels).map_err(Error::Sound)?;
        let finishing = self.feed.shared.finishing.load(Ordering::SeqCst);
        if frames.is_empty() || finishing || !self.is_playing() {
            return Ok(());
        }
        self.pushed += frames.len() as u64;
        self.feed.push(Arc::new(Chunk::new(frames)));
        Ok(())
    }

    /// Says nothing more will be pushed, so it's over once it has played what was.
    pub fn finish(&mut self) {
        self.feed.shared.finishing.store(true, Ordering::SeqCst);
    }

    /// Samples for each moment: 1, or 2, left then right.
    pub fn channels(&self) -> u32 {
        self.channels
    }

    /// How many samples a second it plays, for each of its channels.
    pub fn rate(&self) -> u32 {
        self.rate
    }

    /// How many seconds of what was pushed are still to play: 0 once it's over. A game keeps this
    /// above the longest it might go without pushing, since the stream is silent once it's 0.
    pub fn queued(&self) -> f64 {
        if self.is_playing() {
            (self.pushed - self.feed.shared.played.load(Ordering::SeqCst)) as f64
                / f64::from(self.rate)
        } else {
            0.0
        }
    }

    /// How many seconds of what was pushed have played, silence for want of samples left out.
    pub fn played(&self) -> f64 {
        self.feed.shared.played.load(Ordering::SeqCst) as f64 / f64::from(self.rate)
    }

    /// Changes its volume to `volume` over `fade` seconds. One that isn't a number changes
    /// nothing, and logs a warning.
    pub fn set_volume(&mut self, volume: f32, fade: f32) {
        if let Some(problem) = setting_problem("volume", volume) {
            log::warn!("couldn't change a stream's volume: {problem}");
            return;
        }
        self.feed.start(Fade::Volume {
            volume: volume.max(0.0),
            fade,
        });
    }

    /// Pauses it, fading it out over `fade` seconds, until it's resumed. It keeps what's queued,
    /// and takes more.
    pub fn pause(&mut self, fade: f32) {
        if !self.feed.paused.swap(true, Ordering::SeqCst) {
            self.feed.start(Fade::Pause(fade));
        }
    }

    /// Resumes it where it paused, fading it in over `fade` seconds.
    pub fn resume(&mut self, fade: f32) {
        if self.feed.paused.swap(false, Ordering::SeqCst) {
            self.feed.start(Fade::Resume(fade));
        }
    }

    /// Stops it, fading it out over `fade` seconds, however much is queued. It's over at once, and
    /// can't be resumed.
    pub fn stop(&mut self, fade: f32) {
        self.feed.stop(fade);
    }

    /// Whether it isn't over: neither stopped, nor finished and through what was pushed. A paused
    /// stream is still playing, and so is one with nothing to play yet.
    pub fn is_playing(&self) -> bool {
        self.feed.is_playing()
    }

    /// Whether it's paused: playing, but paused since it was last resumed.
    pub fn is_paused(&self) -> bool {
        self.is_playing() && self.feed.paused.load(Ordering::SeqCst)
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        if self.is_paused() {
            self.stop(0.0);
        } else {
            self.finish();
        }
    }
}

impl fmt::Debug for Stream {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Stream")
            .field("rate", &self.rate)
            .field("channels", &self.channels)
            .field("queued", &self.queued())
            .field("played", &self.played())
            .finish_non_exhaustive()
    }
}

/// Samples pushed together, and those pushed next.
struct Chunk {
    frames: Box<[Frame]>,
    next: OnceLock<Arc<Chunk>>,
}

impl Chunk {
    fn new(frames: Box<[Frame]>) -> Self {
        Self {
            frames,
            next: OnceLock::new(),
        }
    }
}

/// Frees the chunks after it that nothing else holds one at a time, where each freeing the next
/// would run out of stack for a long queue.
impl Drop for Chunk {
    fn drop(&mut self) {
        let mut next = self.next.take();
        while let Some(mut chunk) = next.and_then(Arc::into_inner) {
            next = chunk.next.take();
        }
    }
}

/// What the game and the audio thread tell each other of a stream.
#[derive(Default)]
struct Shared {
    /// Whether the game will push nothing more.
    finishing: AtomicBool,
    /// Frames of those pushed that the mixer has taken.
    played: AtomicU64,
    /// Whether the mixer is through with it.
    ended: AtomicBool,
}

/// The game's half of a stream, which the [`Stream`] and the [`Audio`](crate::audio::Audio)
/// playing it hold.
pub(super) struct Feed {
    shared: Arc<Shared>,
    fades: SyncSender<Fade>,
    /// The chunks from where the mixer was at the last update to the last pushed, in order.
    chunks: Mutex<VecDeque<Arc<Chunk>>>,
    paused: AtomicBool,
    /// Whether the game stopped it. It may be fading out, but it's over.
    stopped: AtomicBool,
}

impl Feed {
    pub fn is_playing(&self) -> bool {
        !self.stopped.load(Ordering::SeqCst) && !self.shared.ended.load(Ordering::SeqCst)
    }

    pub fn stop(&self, fade: f32) {
        if !self.stopped.swap(true, Ordering::SeqCst) {
            self.start(Fade::Stop(fade));
        }
    }

    /// Lets go of the samples the mixer is through with. Returns whether the mixer still has the
    /// stream.
    pub fn advance(&self) -> bool {
        let mut chunks = self.chunks();
        if self.shared.ended.load(Ordering::SeqCst) {
            chunks.clear();
            return false;
        }
        // The mixer holds the chunk it's at, and each chunk the next, so one held only here is
        // behind it. The last is kept for the next to follow.
        while chunks.len() > 1 && Arc::strong_count(&chunks[0]) == 1 {
            chunks.pop_front();
        }
        true
    }

    fn push(&self, chunk: Arc<Chunk>) {
        let mut chunks = self.chunks();
        if let Some(last) = chunks.back() {
            // Nothing follows the last, so this is the first to be set.
            let _ = last.next.set(Arc::clone(&chunk));
        }
        chunks.push_back(chunk);
    }

    fn chunks(&self) -> MutexGuard<'_, VecDeque<Arc<Chunk>>> {
        self.chunks.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn start(&self, fade: Fade) {
        if let Err(TrySendError::Full(fade)) = self.fades.try_send(fade) {
            log::warn!(
                "a stream has too many changes waiting for it, so one was dropped: {fade:?}"
            );
        }
    }
}

/// A stream to play, as kira takes it.
pub(super) struct LiveStream(Box<StreamSound>);

impl SoundData for LiveStream {
    type Error = Infallible;
    type Handle = ();

    fn into_sound(self) -> Result<(Box<dyn Sound>, ()), Infallible> {
        Ok((self.0, ()))
    }
}

/// Where the mixer is in what was pushed.
struct Queue {
    chunk: Arc<Chunk>,
    /// The next frame of the chunk to play.
    at: usize,
    /// Frames played since the stream started.
    played: u64,
}

impl Queue {
    /// The next frame pushed, or none if they've all been played.
    fn next(&mut self) -> Option<Frame> {
        loop {
            if let Some(&frame) = self.chunk.frames.get(self.at) {
                self.at += 1;
                self.played += 1;
                return Some(frame);
            }
            let next = Arc::clone(self.chunk.next.get()?);
            self.chunk = next;
            self.at = 0;
        }
    }
}

/// A stream on the audio thread.
struct StreamSound {
    shared: Arc<Shared>,
    fades: Receiver<Fade>,
    queue: Queue,
    /// Frames of the stream a second.
    rate: u32,
    /// How far the mixer's next frame is from the window's second to its third, in as many parts
    /// as the mixer has frames a second: whole numbers, so it never drifts.
    phase: u64,
    /// The stream's frames round the mixer's next.
    window: [Frame; WINDOW],
    /// How many frames of silence have come after the last of a finished stream.
    drained: usize,
    fader: Fader,
}

impl StreamSound {
    /// The next frame at the mixer's rate of `output` a second. Where that's the stream's own
    /// rate, it's a frame as it was pushed, to the bit.
    fn next(&mut self, output: u64, finishing: bool) -> Frame {
        let [before, at, after, later] = self.window;
        let between = self.phase as f32 / output as f32;
        let frame = interpolate_frame(before, at, after, later, between);
        self.phase += u64::from(self.rate);
        while self.phase >= output {
            self.phase -= output;
            let next = self.queue.next();
            if next.is_none() && finishing {
                self.drained += 1;
            }
            self.window.copy_within(1.., 0);
            self.window[WINDOW - 1] = next.unwrap_or(Frame::ZERO);
        }
        frame
    }

    /// Whether it's finished, with the last of what was pushed out of the window.
    fn is_drained(&self) -> bool {
        self.drained >= WINDOW
    }
}

impl Sound for StreamSound {
    fn process(&mut self, out: &mut [Frame], dt: f64, _info: &Info) {
        out.fill(Frame::ZERO);
        while let Ok(fade) = self.fades.try_recv() {
            self.fader.start(fade);
        }
        // Read before the queue is, so all that was pushed before it was said is in the queue.
        let finishing = self.shared.finishing.load(Ordering::SeqCst);
        let output = (1.0 / dt).round().max(1.0) as u64;
        for frame in out {
            if self.fader.is_silent() {
                break;
            }
            let volume = self.fader.next(dt as f32);
            *frame = self.next(output, finishing) * volume;
            self.fader.settle();
            if self.is_drained() {
                self.fader.end();
            }
        }
        self.shared
            .played
            .store(self.queue.played, Ordering::SeqCst);
        if self.fader.is_stopped() {
            self.shared.ended.store(true, Ordering::SeqCst);
        }
    }

    fn finished(&self) -> bool {
        self.fader.is_stopped()
    }
}

#[cfg(test)]
mod tests {
    use kira::info::MockInfoBuilder;

    use super::*;

    const RATE: u32 = 48_000;

    fn start(rate: u32, settings: StreamSettings) -> (Stream, Arc<Feed>, StreamSound) {
        let (stream, feed, LiveStream(sound)) = Stream::start(rate, &settings).unwrap();
        (stream, feed, *sound)
    }

    /// Renders `sound` for `count` frames at `rate`, in the mixer's buffers of 128.
    fn render(sound: &mut StreamSound, count: usize, rate: u32) -> Vec<Frame> {
        let info = MockInfoBuilder::new().build();
        let mut frames = vec![Frame::ZERO; count];
        for out in frames.chunks_mut(128) {
            sound.process(out, 1.0 / f64::from(rate), &info);
        }
        frames
    }

    /// `count` samples of a tone, from the `from`th on.
    fn tone(from: usize, count: usize) -> Vec<f32> {
        (from..from + count)
            .map(|i| (i as f32 * 0.05).sin() * 0.5)
            .collect()
    }

    /// The left of each frame from the first that isn't silent.
    fn heard(frames: &[Frame]) -> Vec<f32> {
        frames
            .iter()
            .map(|frame| frame.left)
            .skip_while(|&sample| sample == 0.0)
            .collect()
    }

    #[test]
    fn pushes_play_one_after_another_as_they_were_pushed() {
        let (mut stream, _feed, mut sound) = start(RATE, StreamSettings::default());
        // Pieces of every size, a few pushed for each buffer the mixer renders.
        let all = tone(1, 5000);
        let mut out = Vec::new();
        let mut at = 0;
        for size in [1, 7, 300, 128, 0, 900].into_iter().cycle() {
            let end = (at + size).min(all.len());
            stream.push(&all[at..end]).unwrap();
            at = end;
            if stream.queued() * f64::from(RATE) >= 200.0 || at == all.len() {
                out.extend(render(&mut sound, 128, RATE));
            }
            if at == all.len() && stream.queued() == 0.0 {
                break;
            }
        }
        out.extend(render(&mut sound, 128, RATE));
        assert!(out.iter().all(|frame| frame.left == frame.right));
        assert_eq!(heard(&out)[..all.len()], all);
    }

    #[test]
    fn two_channels_are_the_left_and_the_right() {
        let settings = StreamSettings {
            channels: 2,
            ..Default::default()
        };
        let (mut stream, _feed, mut sound) = start(RATE, settings);
        stream.push(&[0.1, -0.1, 0.2, -0.2]).unwrap();
        assert_eq!(stream.queued(), 2.0 / f64::from(RATE));
        let out = render(&mut sound, 128, RATE);
        let first = out.iter().position(|frame| *frame != Frame::ZERO).unwrap();
        assert_eq!(out[first], Frame::new(0.1, -0.1));
        assert_eq!(out[first + 1], Frame::new(0.2, -0.2));
        assert_eq!(out[first + 2], Frame::ZERO);
    }

    #[test]
    fn a_stream_with_nothing_to_play_is_silent_until_its_pushed_more() {
        let (mut stream, _feed, mut sound) = start(RATE, StreamSettings::default());
        assert!(render(&mut sound, 1000, RATE).iter().all(|f| f.left == 0.0));
        assert!(stream.is_playing());
        assert_eq!((stream.queued(), stream.played()), (0.0, 0.0));

        stream.push(&tone(1, 480)).unwrap();
        assert_eq!(stream.queued(), 0.01);
        render(&mut sound, 240, RATE);
        assert_eq!((stream.queued(), stream.played()), (0.005, 0.005));
        render(&mut sound, 1000, RATE);
        // The silence since isn't counted as played.
        assert_eq!((stream.queued(), stream.played()), (0.0, 0.01));
        assert!(stream.is_playing() && !sound.finished());

        stream.push(&tone(481, 480)).unwrap();
        assert_eq!(
            heard(&render(&mut sound, 1000, RATE))[..480],
            tone(481, 480)
        );
        assert_eq!(stream.played(), 0.02);
    }

    #[test]
    fn a_stream_at_another_rate_keeps_its_time_and_pitch() {
        // A second of a tone at half the mixer's rate, and at a rate that divides neither way.
        for rate in [24_000, 44_100, 96_000] {
            let (mut stream, _feed, mut sound) = start(rate, StreamSettings::default());
            let hz = 440.0;
            let sample = |seconds: f64| (seconds * hz * std::f64::consts::TAU).sin() as f32;
            let samples: Vec<f32> = (0..rate)
                .map(|i| sample(f64::from(i) / f64::from(rate)))
                .collect();
            stream.push(&samples).unwrap();
            // A frame is heard three after the mixer takes it.
            let late = 3.0 / f64::from(rate);
            for (i, frame) in render(&mut sound, 40_000, RATE).iter().enumerate().skip(16) {
                let expected = sample(i as f64 / f64::from(RATE) - late);
                assert!(
                    (frame.left - expected).abs() < 0.01,
                    "{rate}: frame {i} is {}, not {expected}",
                    frame.left
                );
            }
            let played = stream.played() - 40_000.0 / f64::from(RATE);
            assert!(played.abs() < 1e-3, "{rate}: {played} s out");
        }
    }

    #[test]
    fn a_finished_stream_plays_what_was_pushed_and_ends() {
        let (mut stream, feed, mut sound) = start(RATE, StreamSettings::default());
        let samples = tone(1, 300);
        stream.push(&samples).unwrap();
        stream.finish();
        stream.push(&samples).unwrap();
        assert_eq!(stream.queued(), 300.0 / 48_000.0, "it takes no more");
        assert!(stream.is_playing(), "it has all of it to play yet");
        assert_eq!(heard(&render(&mut sound, 1000, RATE))[..300], samples);
        assert!(sound.finished() && !stream.is_playing());
        assert_eq!((stream.queued(), stream.played()), (0.0, 300.0 / 48_000.0));
        assert!(!feed.advance(), "the mixer let it go");

        // As one that's dropped does.
        let (mut stream, _feed, mut sound) = start(RATE, StreamSettings::default());
        stream.push(&samples).unwrap();
        drop(stream);
        assert_eq!(heard(&render(&mut sound, 1000, RATE))[..300], samples);
        assert!(sound.finished());

        // One that's paused could never be resumed, so it stops.
        let (mut stream, _feed, mut sound) = start(RATE, StreamSettings::default());
        stream.push(&samples).unwrap();
        stream.pause(0.0);
        render(&mut sound, 1000, RATE);
        drop(stream);
        render(&mut sound, 128, RATE);
        assert!(sound.finished());
    }

    #[test]
    fn stopping_and_pausing_fade_and_wait() {
        let (mut stream, _feed, mut sound) = start(RATE, StreamSettings::default());
        stream.push(&[0.5; 48_000]).unwrap();
        render(&mut sound, 1000, RATE);
        stream.pause(0.01);
        assert!(stream.is_paused() && stream.is_playing());
        let fading = render(&mut sound, 1000, RATE);
        assert!(fading[100].left < 0.5 && fading[100].left > 0.0);
        assert!(sound.fader.is_paused());
        let (played, queued) = (stream.played(), stream.queued());
        assert!(render(&mut sound, 1000, RATE).iter().all(|f| f.left == 0.0));
        assert_eq!((stream.played(), stream.queued()), (played, queued));

        stream.resume(0.0);
        assert!(!stream.is_paused());
        assert_eq!(render(&mut sound, 1000, RATE).last().unwrap().left, 0.5);
        stream.set_volume(0.5, 0.01);
        assert_eq!(render(&mut sound, 1000, RATE).last().unwrap().left, 0.25);

        stream.stop(0.02);
        assert!(!stream.is_playing(), "it's over once it's stopped");
        stream.push(&[0.5]).unwrap();
        assert_eq!(stream.queued(), 0.0);
        assert!(!sound.finished(), "it's fading out");
        render(&mut sound, 1000, RATE);
        assert!(sound.finished());
    }

    #[test]
    fn a_paused_stream_stops_when_asked() {
        let (mut stream, _feed, mut sound) = start(RATE, StreamSettings::default());
        stream.pause(0.0);
        render(&mut sound, 1000, RATE);
        stream.stop(0.5);
        render(&mut sound, 128, RATE);
        assert!(sound.finished(), "nothing is left to fade");
    }

    #[test]
    fn streams_fade_in() {
        let settings = StreamSettings {
            volume: 0.5,
            fade_in: 0.1,
            ..Default::default()
        };
        let (mut stream, _feed, mut sound) = start(RATE, settings);
        stream.push(&[1.0; 9600]).unwrap();
        let out = render(&mut sound, 9600, RATE);
        assert!((out[2400].left - 0.25).abs() < 0.01, "{}", out[2400].left);
        assert_eq!(out[9000].left, 0.5);
    }

    #[test]
    fn samples_played_are_let_go_and_a_long_queue_is_freed() {
        let (mut stream, feed, mut sound) = start(RATE, StreamSettings::default());
        for _ in 0..10 {
            stream.push(&[0.5; 100]).unwrap();
        }
        assert!(feed.advance());
        assert_eq!(feed.chunks().len(), 11, "none has played yet");
        render(&mut sound, 450, RATE);
        assert!(feed.advance());
        assert_eq!(feed.chunks().len(), 6, "the mixer is in the fifth");
        render(&mut sound, 1000, RATE);
        assert!(feed.advance());
        assert_eq!(feed.chunks().len(), 1, "the last is kept for the next");
        stream.push(&[0.25]).unwrap();
        assert_eq!(heard(&render(&mut sound, 128, RATE))[0], 0.25);

        // The mixer is left holding all of a queue long enough to run out of stack freed one
        // inside another.
        for _ in 0..200_000 {
            stream.push(&[0.5]).unwrap();
        }
        stream.stop(0.0);
        drop((stream, feed));
        drop(sound);
    }

    #[test]
    fn a_stream_is_fed_from_another_thread_than_plays_it() {
        let (mut stream, feed, mut sound) = start(RATE, StreamSettings::default());
        let all = tone(1, 100_000);
        let played = std::thread::scope(|scope| {
            let mixer = scope.spawn(move || {
                let mut out = Vec::new();
                while !sound.finished() {
                    out.extend(render(&mut sound, 128, RATE));
                }
                out
            });
            for samples in all.chunks(333) {
                stream.push(samples).unwrap();
                feed.advance();
            }
            stream.finish();
            mixer.join().unwrap()
        });
        // Silence comes between pushes wherever the mixer got ahead of them, and nothing else.
        let sounding: Vec<f32> = heard(&played).into_iter().filter(|&s| s != 0.0).collect();
        assert_eq!(sounding, all);
        assert!(!stream.is_playing());
    }

    #[test]
    fn what_a_stream_cant_be_says_why() {
        let problem = |rate, settings: StreamSettings| {
            let err = Stream::start(rate, &settings).err().unwrap();
            err.to_string()
        };
        let defaults = StreamSettings::default();
        assert!(problem(0, defaults).contains("rate"));
        let channels = StreamSettings {
            channels: 3,
            ..defaults
        };
        assert!(problem(RATE, channels).contains("1 channel or 2"));
        let volume = StreamSettings {
            volume: f32::NAN,
            ..defaults
        };
        assert!(problem(RATE, volume).contains("volume must be a number"));
        let fade_in = StreamSettings {
            fade_in: f32::INFINITY,
            ..defaults
        };
        assert!(problem(RATE, fade_in).contains("fade_in must be a number"));

        let stereo = StreamSettings {
            channels: 2,
            ..defaults
        };
        let (mut stream, _feed, _sound) = start(RATE, stereo);
        let err = stream.push(&[0.0; 3]).unwrap_err().to_string();
        assert!(err.contains("each of 2 channels"), "{err}");
        let err = stream.push(&[0.0, f32::NAN]).unwrap_err().to_string();
        assert!(err.contains("sample 1 must be a number"), "{err}");
        assert_eq!(stream.queued(), 0.0, "none of them was taken");
        stream.set_volume(f32::NAN, 0.0);
        stream.push(&[]).unwrap();
    }
}
