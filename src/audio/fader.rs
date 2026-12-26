//! The volume of a sound the engine renders itself on the audio thread, such as a song or a stream:
//! fading as the game asks, and fading out before it pauses or stops.

/// The least time stopping, pausing or resuming a sound takes, in seconds, so it never clicks.
const MIN_FADE: f32 = 0.005;

/// A change to a sound's volume, or to whether it plays, over some seconds.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Fade {
    Volume { volume: f32, fade: f32 },
    Pause(f32),
    Resume(f32),
    Stop(f32),
}

/// What happens once a sound's volume has faded to where it's going.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Then {
    Play,
    Pause,
    Stop,
}

/// A sound's volume, and whether it's paused or stopped, as the [`Fade`]s asked of it say.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Fader {
    gain: Gain,
    /// The volume it plays at, unless it's fading out.
    volume: f32,
    then: Then,
    paused: bool,
    stopped: bool,
}

impl Fader {
    /// A sound starting, fading in to `volume` over `fade_in` seconds.
    pub fn new(volume: f32, fade_in: f32) -> Self {
        let mut gain = Gain::at(0.0);
        gain.to(volume, fade_in);
        Self {
            gain,
            volume,
            then: Then::Play,
            paused: false,
            stopped: false,
        }
    }

    /// Starts `fade`.
    pub fn start(&mut self, fade: Fade) {
        match fade {
            Fade::Volume { volume, fade } => {
                self.volume = volume;
                if self.then == Then::Play && !self.paused {
                    self.gain.to(volume, fade);
                }
            }
            Fade::Pause(fade) => {
                if self.then == Then::Play {
                    self.then = Then::Pause;
                    self.gain.to(0.0, fade.max(MIN_FADE));
                }
            }
            Fade::Resume(fade) => {
                if self.then != Then::Stop {
                    self.paused = false;
                    self.then = Then::Play;
                    self.gain.to(self.volume, fade.max(MIN_FADE));
                }
            }
            Fade::Stop(fade) => {
                self.then = Then::Stop;
                self.gain.to(0.0, fade.max(MIN_FADE));
                // Paused, it renders nothing, so no fade would ever arrive to stop it, and the
                // mixer would keep it, and its place among the track's sounds, for good.
                if self.paused {
                    self.stopped = true;
                }
            }
        }
    }

    /// The volume after `dt` more seconds.
    pub fn next(&mut self, dt: f32) -> f32 {
        self.gain.next(dt)
    }

    /// Pauses or stops the sound, if it has faded out to.
    pub fn settle(&mut self) {
        if self.gain.arrived() {
            match self.then {
                Then::Play => {}
                Then::Pause => self.paused = true,
                Then::Stop => self.stopped = true,
            }
        }
    }

    /// Stops the sound at once, as when it has nothing left to play.
    pub fn end(&mut self) {
        self.stopped = true;
    }

    #[cfg(test)]
    pub fn is_paused(&self) -> bool {
        self.paused
    }

    /// Whether it's over, so the mixer can let it go.
    pub fn is_stopped(&self) -> bool {
        self.stopped
    }

    /// Whether it's paused or stopped, so there's nothing to render.
    pub fn is_silent(&self) -> bool {
        self.paused || self.stopped
    }
}

/// A volume fading toward where it's going.
#[derive(Clone, Copy, Debug)]
struct Gain {
    volume: f32,
    target: f32,
    /// How far it moves a second.
    speed: f32,
}

impl Gain {
    fn at(volume: f32) -> Self {
        Self {
            volume,
            target: volume,
            speed: 0.0,
        }
    }

    /// Fades to `target` over `fade` seconds.
    fn to(&mut self, target: f32, fade: f32) {
        self.target = target;
        self.speed = if fade > 0.0 {
            (target - self.volume).abs() / fade
        } else {
            f32::INFINITY
        };
    }

    /// Its volume after `dt` more seconds.
    fn next(&mut self, dt: f32) -> f32 {
        let step = self.speed * dt;
        self.volume = if (self.target - self.volume).abs() <= step {
            self.target
        } else {
            self.volume + step.copysign(self.target - self.volume)
        };
        self.volume
    }

    fn arrived(&self) -> bool {
        self.volume == self.target
    }
}
