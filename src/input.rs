//! Keyboard, mouse and gamepad input, queried by key, by button, or by named action.

use std::{
    collections::{HashMap, HashSet},
    fmt,
    hash::Hash,
    str::FromStr,
};

use winit::keyboard::KeyCode;

use crate::math::Rect;

/// How far a button or a stick's direction must be pushed, from 0 to 1, to be held.
const PRESS: f32 = 0.5;
/// How far a held button or stick's direction must fall back, from 0 to 1, to be released: below
/// [`PRESS`], so one resting near the line doesn't flicker between the two.
const RELEASE: f32 = 0.4;
/// How far a stick moves from its middle, from 0 to 1, before it counts as pushed at all, since
/// sticks rarely come to rest exactly in the middle.
const STICK_DEAD_ZONE: f32 = 0.15;
/// How far a stick must move from its middle to count as pushed all the way, since many don't
/// reach their edges, least of all on the diagonals.
const STICK_FULL: f32 = 0.95;
/// How many logical pixels a touchpad scrolls for a notch of a mouse wheel: what egui scrolls for
/// a line, by its authors' consensus.
const PIXELS_PER_NOTCH: f64 = 40.0;

/// Keyboard, mouse and gamepad state for the current frame, available from
/// [`Context::input`](crate::Context::input).
///
/// Games usually bind named actions (such as `"confirm"`) to keys, mouse buttons and gamepad
/// buttons with [`Input::bind`] and query those, so controls can be rebound without touching game
/// code. Keys, mouse buttons and gamepads can also be queried directly.
///
/// A key or button is *pressed* or *released* on the frame its state changed, and *held* while it
/// is down. One tapped between two frames counts as both pressed and released on the next frame,
/// so quick taps are never lost.
///
/// A key held down isn't pressed again, but it *repeats* as the system repeats keys: after a
/// delay, then at a steady rate, both as the player's settings say. [`Input::key_repeated`] and
/// [`Input::repeated`] tell of repeats, so a game that takes a step for each press and each
/// repeat walks while a key is held.
///
/// Keys are physical, the same wherever the player's layout puts their letters. What they type
/// is [`Input::text`], the characters the player's layout made of them: Shift and the key a US
/// layout has `.` on type `>`, but on a German one, `:`.
///
/// A screen that lets players choose their own controls asks [`Input::pressed_controls`] what
/// they pressed, and binds it, showing what an action is bound to from [`Input::bindings`].
/// Keyboard shortcuts, such as Ctrl+S, are read from [`Input::key_presses`], which names keys for
/// what they type and says which modifiers were held.
///
/// A game that turns a view with the mouse, as a first-person one does, captures it with
/// [`Input::set_mouse_captured`], which hides the cursor and holds it in the window, and reads
/// how far the mouse moved from [`Input::mouse_motion`].
#[derive(Debug, Default)]
pub struct Input {
    focus_lost: bool,
    keys: Buttons<Key>,
    mouse_buttons: Buttons<MouseButton>,
    mouse_position: Option<[f32; 2]>,
    /// Whether the game has captured the mouse, or has asked to: the window captures it once the
    /// frame is done, and releases it here if it can't.
    mouse_captured: bool,
    /// How far the mouse moved since the last update while it was captured, in its own units:
    /// `x` to the right, `y` toward the player.
    mouse_motion: [f32; 2],
    /// How far the mouse wheel turned since the last update, in notches: `x` to the right, `y`
    /// away from the player.
    wheel: [f32; 2],
    /// Every gamepad connected since the game started, by number: gamepad 1 is first. Those
    /// disconnected keep their number, for when they come back.
    gamepads: Vec<Gamepad>,
    /// The keys, mouse buttons and gamepad buttons pressed since the last update, in the order
    /// they were, each once.
    pressed_controls: Vec<Control>,
    actions: HashMap<String, Binding>,
    /// The keys pressed since the last update, for shortcuts, in the order they were.
    key_presses: Vec<KeyPress>,
    /// What was typed since the last update.
    text: String,
    /// What the input method is composing.
    composition: String,
    /// Where the game shows what's typed with an input method, while it takes one.
    input_method: Option<Rect>,
}

/// What an action is bound to.
#[derive(Debug)]
struct Binding {
    /// Its keys, mouse buttons and gamepad buttons, in the order they were bound.
    controls: Vec<Control>,
    /// The gamepad whose buttons count, or `None` for any gamepad's.
    gamepad: Option<u32>,
}

impl Binding {
    fn keys(&self) -> impl Iterator<Item = Key> + '_ {
        self.controls.iter().filter_map(|&control| match control {
            Control::Key(key) => Some(key),
            Control::Mouse(_) | Control::Button(_) => None,
        })
    }

    fn mouse_buttons(&self) -> impl Iterator<Item = MouseButton> + '_ {
        self.controls.iter().filter_map(|&control| match control {
            Control::Mouse(button) => Some(button),
            Control::Key(_) | Control::Button(_) => None,
        })
    }

    fn buttons(&self) -> impl Iterator<Item = GamepadButton> + '_ {
        self.controls.iter().filter_map(|&control| match control {
            Control::Button(button) => Some(button),
            Control::Key(_) | Control::Mouse(_) => None,
        })
    }
}

impl Input {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// Binds `action` to `controls`, keys, mouse buttons and gamepad buttons, replacing what it
    /// was bound to before. Its gamepad buttons are any gamepad's: [`Input::bind_gamepad`] binds
    /// one gamepad's.
    pub fn bind(
        &mut self,
        action: impl Into<String>,
        controls: impl IntoIterator<Item = impl Into<Control>>,
    ) {
        self.bind_to(action.into(), controls.into_iter().map(Into::into), None);
    }

    /// Binds `action` to `controls`, as [`Input::bind`] does, but only `gamepad`'s buttons count,
    /// as when each player has a gamepad of their own. Gamepads are numbered from 1.
    pub fn bind_gamepad(
        &mut self,
        action: impl Into<String>,
        gamepad: u32,
        controls: impl IntoIterator<Item = impl Into<Control>>,
    ) {
        self.bind_to(
            action.into(),
            controls.into_iter().map(Into::into),
            Some(gamepad),
        );
    }

    pub(crate) fn bind_to(
        &mut self,
        action: String,
        controls: impl IntoIterator<Item = Control>,
        gamepad: Option<u32>,
    ) {
        let binding = Binding {
            controls: controls.into_iter().collect(),
            gamepad,
        };
        self.actions.insert(action, binding);
    }

    /// What `action` is bound to: its keys, mouse buttons and gamepad buttons, in the order they
    /// were bound, so the first is the one to show the player. Nothing, for an action that isn't
    /// bound.
    pub fn bindings(&self, action: &str) -> &[Control] {
        self.actions
            .get(action)
            .map_or(&[], |binding| &binding.controls)
    }

    /// The gamepad whose buttons count for `action`, if it was bound to one gamepad's with
    /// [`Input::bind_gamepad`].
    pub fn bound_gamepad(&self, action: &str) -> Option<u32> {
        self.actions.get(action)?.gamepad
    }

    /// Forgets every action's binding and lets go of any input method and of the mouse, if it's
    /// captured, as for a game starting again in the same window, which captures the mouse
    /// again if it wants it, and leaves the player their cursor if it fails to start. What's
    /// held stays held.
    pub(crate) fn clear_bindings(&mut self) {
        self.actions.clear();
        self.set_input_method(None);
        self.set_mouse_captured(false);
    }

    /// Whether `key` is down.
    pub fn key_held(&self, key: Key) -> bool {
        self.keys.held.contains(&key)
    }

    /// Whether `key` went down this frame.
    pub fn key_pressed(&self, key: Key) -> bool {
        self.keys.pressed.contains(&key)
    }

    /// Whether `key` went up this frame.
    pub fn key_released(&self, key: Key) -> bool {
        self.keys.released.contains(&key)
    }

    /// Whether the system repeated `key` this frame, as it does while a key is held: after a
    /// delay, then at a steady rate. The press that started it isn't a repeat, so a game that
    /// acts when `key_pressed(key) || key_repeated(key)` acts once as the key goes down, then
    /// again for each repeat.
    pub fn key_repeated(&self, key: Key) -> bool {
        self.keys.repeated.contains(&key)
    }

    /// Whether anything bound to `action` is down. Unbound actions are never held.
    pub fn held(&self, action: &str) -> bool {
        self.any_bound(action, Self::key_held, Self::mouse_held, Gamepad::held)
    }

    /// Whether anything bound to `action` went down this frame.
    pub fn pressed(&self, action: &str) -> bool {
        self.any_bound(
            action,
            Self::key_pressed,
            Self::mouse_pressed,
            Gamepad::pressed,
        )
    }

    /// Whether anything bound to `action` went up this frame.
    pub fn released(&self, action: &str) -> bool {
        self.any_bound(
            action,
            Self::key_released,
            Self::mouse_released,
            Gamepad::released,
        )
    }

    /// Whether a key bound to `action` repeated this frame, as [`Input::key_repeated`] tells.
    /// Mouse and gamepad buttons don't repeat, since the system repeats only keys.
    pub fn repeated(&self, action: &str) -> bool {
        self.any_bound(action, Self::key_repeated, |_, _| false, |_, _| false)
    }

    /// What was typed for this update, in order: the characters the player's keyboard layout
    /// made of the keys pressed and repeated, with what dead keys and an
    /// [input method](Input::set_input_method) compose. Control characters, such as Enter's and
    /// Backspace's, aren't text, and neither is what's typed with Control (but not Alt, since
    /// Control and Alt together are AltGr on Windows) or the Command or Windows key, which make
    /// shortcuts. Text the interface takes, as a focused text field does, isn't the game's.
    ///
    /// On macOS, dead keys compose only while the game takes an input method; otherwise they and
    /// the keys after them type each on their own.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The text the input method is composing, while it is, to show where it will go: until the
    /// player chooses what it becomes, which [`Input::text`] then has. Empty while it isn't, and
    /// while the game takes no input method.
    pub fn composition(&self) -> &str {
        &self.composition
    }

    /// Takes the system's input method while `area` is `Some`, as games that ask for a name do:
    /// the method players of Chinese, Japanese or Korean type with, among others, which composes
    /// characters from several keys. It shows what it offers beside `area`, a rectangle in canvas
    /// pixels around where the text goes, while [`Input::composition`] holds what it's composing,
    /// for the game to show there.
    ///
    /// While it composes, the keys the player types reach it rather than the game. Games take
    /// none by default, so every key reaches them.
    pub fn set_input_method(&mut self, area: Option<Rect>) {
        self.input_method = area;
        if area.is_none() {
            self.composition.clear();
        }
    }

    /// Where the game shows what's typed with an input method, while it takes one.
    pub fn input_method(&self) -> Option<Rect> {
        self.input_method
    }

    /// How far `action` is pushed, from 0 to 1: 1 while one of its keys or mouse buttons is held,
    /// and otherwise the furthest of its gamepad buttons is pushed, which for a trigger or a
    /// stick's direction can be anywhere between. Unbound actions are never pushed.
    pub fn strength(&self, action: &str) -> f32 {
        let Some(binding) = self.actions.get(action) else {
            return 0.0;
        };
        if binding.keys().any(|key| self.key_held(key))
            || binding.mouse_buttons().any(|b| self.mouse_held(b))
        {
            return 1.0;
        }
        self.matching_gamepads(binding.gamepad)
            .flat_map(|gamepad| binding.buttons().map(|button| gamepad.strength(button)))
            .fold(0.0, f32::max)
    }

    /// An axis made of two actions, from -1 to 1: how far `positive` is pushed less how far
    /// `negative` is. Bound to keys, it's -1, 0 or 1; bound to a stick's two directions, it's
    /// where the stick is along them.
    pub fn axis(&self, negative: &str, positive: &str) -> f32 {
        self.strength(positive) - self.strength(negative)
    }

    /// Whether the window lost focus since the previous update, even if it regained focus
    /// before this one. A game can cancel a drag before handling the buttons released on blur.
    pub fn focus_lost(&self) -> bool {
        self.focus_lost
    }

    /// The cursor's position in canvas pixels, or `None` while it is outside the window. With a
    /// fixed [`Resolution`](crate::graphics::Resolution), positions over the black bars fall
    /// outside the canvas. Use [`Camera::canvas_to_world`](crate::graphics::Camera::canvas_to_world)
    /// to find the world position under the cursor. While the mouse is
    /// [captured](Input::set_mouse_captured) there's no cursor, so it's `None`.
    pub fn mouse_position(&self) -> Option<[f32; 2]> {
        self.mouse_position.filter(|_| !self.mouse_captured)
    }

    /// Captures the mouse, or with `false`, releases it. While it's captured, the cursor is
    /// hidden and held in the window, so the mouse moves without reaching an edge, and
    /// [`Input::mouse_motion`] tells how far it moved, as a game turning a first-person view by
    /// it wants. There being no cursor, [`Input::mouse_position`] is `None`, and the mouse's
    /// buttons and wheel are the game's wherever they're pressed, not the interface's.
    ///
    /// The window captures the mouse once this frame is done: it locks the cursor where the
    /// system can, and otherwise confines it to the window. One that can't, as a window without
    /// focus can't, logs a warning, and the mouse is released again. When the window loses focus
    /// the mouse is released, and stays released, so a game captures it again when the player
    /// comes back to it, as on a click. The engine binds no key to release it: games bind their
    /// own, such as Escape.
    ///
    /// On the web, a page may capture the mouse only just after the player clicks or presses a
    /// key, and the browser's Escape releases it without telling the game.
    ///
    /// A [`Simulation`](crate::headless::Simulation) only notes it.
    pub fn set_mouse_captured(&mut self, captured: bool) {
        self.mouse_captured = captured;
        if !captured {
            self.mouse_motion = [0.0, 0.0];
        }
    }

    /// Whether the mouse is captured: as the game last [set it](Input::set_mouse_captured),
    /// unless the window couldn't capture it or has lost focus since.
    pub fn mouse_captured(&self) -> bool {
        self.mouse_captured
    }

    /// How far the mouse moved for this update while it's [captured](Input::set_mouse_captured),
    /// as `[x, y]`: `x` is positive moved right, and `y` positive moved toward the player, as
    /// canvas pixels grow. Moves between two updates add up, and each is seen by one update.
    /// `[0.0, 0.0]` while the mouse isn't captured.
    ///
    /// It's in the mouse's own units, not canvas pixels: what the mouse reports before the system
    /// speeds up the cursor, where the system tells (Windows and Linux), and otherwise how far the
    /// cursor would have moved (macOS and the web). Mice differ in how much they report for the
    /// same move, so a game multiplies it by a sensitivity the player can set.
    pub fn mouse_motion(&self) -> [f32; 2] {
        self.mouse_motion
    }

    /// Whether `button` is down.
    pub fn mouse_held(&self, button: MouseButton) -> bool {
        self.mouse_buttons.held.contains(&button)
    }

    /// Whether `button` went down this frame.
    pub fn mouse_pressed(&self, button: MouseButton) -> bool {
        self.mouse_buttons.pressed.contains(&button)
    }

    /// Whether `button` went up this frame.
    pub fn mouse_released(&self, button: MouseButton) -> bool {
        self.mouse_buttons.released.contains(&button)
    }

    /// Gamepad `number`, counting from 1 in the order they were first connected, if it has ever
    /// been connected. A gamepad keeps its number while it's disconnected, and gets it back when
    /// it's connected again.
    pub fn gamepad(&self, number: u32) -> Option<&Gamepad> {
        let index = usize::try_from(number).ok()?.checked_sub(1)?;
        self.gamepads.get(index)
    }

    /// The gamepads connected now, and their numbers, in order.
    pub fn gamepads(&self) -> impl Iterator<Item = (u32, &Gamepad)> {
        (1..)
            .zip(&self.gamepads)
            .filter(|(_, gamepad)| gamepad.connected)
    }

    /// Gamepad `number`, or with `None`, every gamepad.
    pub(crate) fn matching_gamepads(&self, number: Option<u32>) -> impl Iterator<Item = &Gamepad> {
        (1..)
            .zip(&self.gamepads)
            .filter(move |&(n, _)| number.is_none_or(|number| number == n))
            .map(|(_, gamepad)| gamepad)
    }

    /// How far the mouse wheel turned for this update, in notches, as `[x, y]`: `y` is positive
    /// turned away from the player, as to scroll up, and negative turned toward them, and `x`,
    /// for a wheel that tilts, positive tilted right. A touchpad scrolls by fractions of a notch,
    /// one for every 40 points. Turns over the interface are its own, as clicks are.
    pub fn wheel(&self) -> [f32; 2] {
        self.wheel
    }

    /// The keys, mouse buttons and gamepad buttons pressed for this update, in the order they
    /// were pressed, as a screen that lets players choose their controls asks which they pressed,
    /// then binds it. Gamepad buttons are any gamepad's, sticks' directions among them. A key the
    /// system repeats isn't pressed again, and the keys and clicks the interface takes aren't the
    /// game's.
    pub fn pressed_controls(&self) -> &[Control] {
        &self.pressed_controls
    }

    /// The keys pressed for this update, in the order they were pressed, for a game's keyboard
    /// shortcuts, such as Ctrl+S: each named for what it types on the player's layout with no
    /// modifiers held, or else, for a key that types nothing a press is named for, by where it is
    /// (see [`KeyPress::key_name`]), with the modifiers held as it was pressed. So Control and the
    /// key labelled Z on a French keyboard is `"Z"` with `ctrl`, where [`Input::key_pressed`] has
    /// it as [`Key::W`]. On the web, Shift held, it's named for what it types with Shift.
    ///
    /// A key the system repeats isn't pressed again, the keys the interface takes aren't the
    /// game's, and a window that loses focus drops those pressed before, as for a shortcut that
    /// took the player elsewhere.
    pub fn key_presses(&self) -> &[KeyPress] {
        &self.key_presses
    }

    fn any_bound(
        &self,
        action: &str,
        key: impl Fn(&Self, Key) -> bool,
        mouse: impl Fn(&Self, MouseButton) -> bool,
        button: impl Fn(&Gamepad, GamepadButton) -> bool,
    ) -> bool {
        self.actions.get(action).is_some_and(|binding| {
            binding.keys().any(|k| key(self, k))
                || binding.mouse_buttons().any(|b| mouse(self, b))
                || self
                    .matching_gamepads(binding.gamepad)
                    .any(|gamepad| binding.buttons().any(|b| button(gamepad, b)))
        })
    }

    /// Notes that `control` was pressed for this update, unless it was already.
    fn note_pressed(pressed: &mut Vec<Control>, control: Control) {
        if !pressed.contains(&control) {
            pressed.push(control);
        }
    }

    pub(crate) fn key_down(&mut self, key: Key) {
        if self.keys.down(key) {
            Self::note_pressed(&mut self.pressed_controls, Control::Key(key));
        }
    }

    /// Repeats `key`, as the system does while a key is held. A repeat of a key that isn't held,
    /// as when the window gains focus while it's down, presses it.
    pub(crate) fn key_repeat(&mut self, key: Key) {
        if self.keys.repeat(key) {
            Self::note_pressed(&mut self.pressed_controls, Control::Key(key));
        }
    }

    pub(crate) fn key_up(&mut self, key: Key) {
        self.keys.up(key);
    }

    /// Notes a press of a key for shortcuts, as [`Input::key_presses`] has them.
    pub(crate) fn press_key(&mut self, press: KeyPress) {
        self.key_presses.push(press);
    }

    /// Adds `text` to what was typed, without its control characters, nor those in the private
    /// use areas, which macOS types for keys such as Delete. An input method's composing ends.
    pub(crate) fn type_text(&mut self, text: &str) {
        self.text.extend(text.chars().filter(|&c| is_text(c)));
        self.composition.clear();
    }

    /// Sets what the input method is composing, while the game takes one.
    pub(crate) fn compose(&mut self, text: &str) {
        if self.input_method.is_some() {
            text.clone_into(&mut self.composition);
        }
    }

    pub(crate) fn mouse_down(&mut self, button: MouseButton) {
        if self.mouse_buttons.down(button) {
            Self::note_pressed(&mut self.pressed_controls, Control::Mouse(button));
        }
    }

    pub(crate) fn mouse_up(&mut self, button: MouseButton) {
        self.mouse_buttons.up(button);
    }

    pub(crate) fn set_mouse_position(&mut self, position: Option<[f32; 2]>) {
        self.mouse_position = position;
    }

    /// Moves the mouse by `x`, `y`, as [`Input::mouse_motion`] has them, which counts only while
    /// the mouse is captured.
    pub(crate) fn move_mouse_by(&mut self, [x, y]: [f32; 2]) {
        if self.mouse_captured {
            self.mouse_motion[0] += x;
            self.mouse_motion[1] += y;
        }
    }

    /// Turns the mouse wheel by `x`, `y` notches, as [`Input::wheel`] has them.
    pub(crate) fn turn_wheel(&mut self, [x, y]: [f32; 2]) {
        self.wheel[0] += x;
        self.wheel[1] += y;
    }

    /// Turns the mouse wheel as winit says it turned, on a window whose scale factor is
    /// `scale_factor`: in lines, which are notches, or in physical pixels, as touchpads scroll.
    /// winit's `x` is positive the other way.
    pub(crate) fn turn_wheel_by(
        &mut self,
        delta: winit::event::MouseScrollDelta,
        scale_factor: f64,
    ) {
        let [x, y] = match delta {
            winit::event::MouseScrollDelta::LineDelta(x, y) => [x, y],
            winit::event::MouseScrollDelta::PixelDelta(pixels) => {
                let notches = |pixels: f64| (pixels / scale_factor / PIXELS_PER_NOTCH) as f32;
                [notches(pixels.x), notches(pixels.y)]
            }
        };
        self.turn_wheel([-x, y]);
    }

    /// Connects gamepad `number`, called `name`: a new one, or one that was disconnected.
    /// Numbers start at 1.
    pub(crate) fn connect_gamepad(&mut self, number: u32, name: String) {
        let Some(index) = (number as usize).checked_sub(1) else {
            return;
        };
        if self.gamepads.len() <= index {
            self.gamepads.resize_with(index + 1, Gamepad::default);
        }
        let gamepad = &mut self.gamepads[index];
        gamepad.name = name;
        gamepad.connected = true;
    }

    /// Disconnects gamepad `number`, releasing everything held on it.
    pub(crate) fn disconnect_gamepad(&mut self, number: u32) {
        if let Some(gamepad) = self.gamepad_mut(number) {
            gamepad.release_all();
            gamepad.connected = false;
        }
    }

    /// Sets how far `button` on gamepad `number` is pushed, from 0 to 1. A stick's direction
    /// moves the stick, that way or back to the middle.
    pub(crate) fn set_gamepad_button(&mut self, number: u32, button: GamepadButton, strength: f32) {
        let pressed = &mut self.pressed_controls;
        if let Some(gamepad) = gamepad_mut(&mut self.gamepads, number) {
            gamepad.set_button(button, strength, pressed);
        }
    }

    /// Moves `stick` on gamepad `number` along one axis, `x` or `y` (`y` down), from -1 to 1.
    pub(crate) fn set_gamepad_axis(&mut self, number: u32, stick: Stick, axis: Axis, value: f32) {
        let pressed = &mut self.pressed_controls;
        if let Some(gamepad) = gamepad_mut(&mut self.gamepads, number) {
            gamepad.set_axis(stick, axis, value, pressed);
        }
    }

    fn gamepad_mut(&mut self, number: u32) -> Option<&mut Gamepad> {
        gamepad_mut(&mut self.gamepads, number)
    }

    /// Releases every held key and button, and the mouse if it's captured, for when the window
    /// loses focus and stops receiving input events.
    pub(crate) fn lose_focus(&mut self) {
        self.focus_lost = true;
        self.key_presses.clear();
        self.set_mouse_captured(false);
        self.keys.release_all();
        self.mouse_buttons.release_all();
        for gamepad in &mut self.gamepads {
            gamepad.release_all();
        }
    }

    /// Clears this frame's presses, releases, text, turns of the wheel and moves of the mouse.
    /// Call after the game has updated.
    pub(crate) fn end_frame(&mut self) {
        self.focus_lost = false;
        self.text.clear();
        self.wheel = [0.0, 0.0];
        self.mouse_motion = [0.0, 0.0];
        self.pressed_controls.clear();
        self.key_presses.clear();
        self.keys.end_frame();
        self.mouse_buttons.end_frame();
        for gamepad in &mut self.gamepads {
            gamepad.buttons.end_frame();
        }
    }
}

/// Gamepad `number` of `gamepads`, numbered from 1.
fn gamepad_mut(gamepads: &mut [Gamepad], number: u32) -> Option<&mut Gamepad> {
    let index = usize::try_from(number).ok()?.checked_sub(1)?;
    gamepads.get_mut(index)
}

/// A gamepad's state, from [`Input::gamepad`].
///
/// Its buttons include its sticks' directions, such as [`GamepadButton::LeftStickLeft`], each
/// pushed as far as the stick is that way, so a stick can be bound to actions as the D-pad is.
/// Sticks are measured from a dead zone around their middle, inside which they count as at rest,
/// to a little short of their edge, where they count as pushed all the way. A button or a
/// direction is held once it's pushed halfway, and released when it falls back below 0.4.
#[derive(Debug, Default)]
pub struct Gamepad {
    name: String,
    connected: bool,
    buttons: Buttons<GamepadButton>,
    /// How far each button is pushed, from 0 to 1, by `GamepadButton as usize`.
    strengths: [f32; GamepadButton::ALL.len()],
    /// Where each stick is, `x` and `y` from -1 to 1 (`y` down), before the dead zone, by
    /// `Stick as usize`.
    sticks: [[f32; 2]; 2],
}

impl Gamepad {
    /// The name its driver gives it, such as `"Xbox Controller"`.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Whether it's connected. A gamepad that isn't has nothing held.
    pub fn is_connected(&self) -> bool {
        self.connected
    }

    /// Whether `button` is down.
    pub fn held(&self, button: GamepadButton) -> bool {
        self.buttons.held.contains(&button)
    }

    /// Whether `button` went down this frame.
    pub fn pressed(&self, button: GamepadButton) -> bool {
        self.buttons.pressed.contains(&button)
    }

    /// Whether `button` went up this frame.
    pub fn released(&self, button: GamepadButton) -> bool {
        self.buttons.released.contains(&button)
    }

    /// How far `button` is pushed, from 0 to 1: a trigger, or a stick's direction, can be
    /// anywhere between.
    pub fn strength(&self, button: GamepadButton) -> f32 {
        self.strengths[button as usize]
    }

    /// Pushes `button` `strength` of the way, noting it in `pressed` if that presses it.
    fn set_button(&mut self, button: GamepadButton, strength: f32, pressed: &mut Vec<Control>) {
        let strength = strength.clamp(0.0, 1.0);
        if let Some((stick, axis, sign)) = button.stick_direction() {
            let value = &mut self.sticks[stick as usize][axis as usize];
            // Pushing one way moves the stick that way; letting go of a way the stick isn't
            // pushed leaves it where it is.
            if strength > 0.0 {
                *value = sign * strength;
            } else if *value * sign > 0.0 {
                *value = 0.0;
            }
            self.update_stick(stick, pressed);
            return;
        }
        self.strengths[button as usize] = strength;
        self.update_held(button, pressed);
    }

    fn set_axis(&mut self, stick: Stick, axis: Axis, value: f32, pressed: &mut Vec<Control>) {
        self.sticks[stick as usize][axis as usize] = value.clamp(-1.0, 1.0);
        self.update_stick(stick, pressed);
    }

    /// Works out how far `stick` is pushed each way from where it is.
    fn update_stick(&mut self, stick: Stick, pressed: &mut Vec<Control>) {
        let [x, y] = dead_zoned(self.sticks[stick as usize]);
        let [up, down, left, right] = stick.directions();
        for (button, strength) in [(up, -y), (down, y), (left, -x), (right, x)] {
            self.strengths[button as usize] = strength.max(0.0);
            self.update_held(button, pressed);
        }
    }

    /// Holds or releases `button` by how far it's pushed, noting it in `pressed` if that presses
    /// it.
    fn update_held(&mut self, button: GamepadButton, pressed: &mut Vec<Control>) {
        let strength = self.strengths[button as usize];
        if strength >= PRESS {
            if self.buttons.down(button) {
                Input::note_pressed(pressed, Control::Button(button));
            }
        } else if strength < RELEASE {
            self.buttons.up(button);
        }
    }

    fn release_all(&mut self) {
        self.buttons.release_all();
        self.strengths = Default::default();
        self.sticks = Default::default();
    }
}

/// Where a stick at `position` counts as: at rest inside the dead zone around its middle, pushed
/// all the way near its edge, and in between, as far as it is between the two, in the direction
/// it's pushed.
fn dead_zoned([x, y]: [f32; 2]) -> [f32; 2] {
    let distance = (x * x + y * y).sqrt();
    if distance <= STICK_DEAD_ZONE {
        return [0.0, 0.0];
    }
    let pushed = ((distance - STICK_DEAD_ZONE) / (STICK_FULL - STICK_DEAD_ZONE)).min(1.0);
    let scale = pushed / distance;
    [x * scale, y * scale]
}

/// Whether `c` is text that's typed: not a control character, as Enter, Tab and Backspace type,
/// nor in a private use area, where macOS puts keys such as the arrows and Delete.
fn is_text(c: char) -> bool {
    let private = matches!(c, '\u{e000}'..='\u{f8ff}' | '\u{f0000}'..='\u{ffffd}' | '\u{100000}'..='\u{10fffd}');
    !c.is_control() && !private
}

/// Held, pressed, released and repeated state for a set of keys or buttons. Only keys repeat.
#[derive(Debug)]
struct Buttons<T> {
    held: HashSet<T>,
    pressed: HashSet<T>,
    released: HashSet<T>,
    repeated: HashSet<T>,
}

impl<T> Default for Buttons<T> {
    fn default() -> Self {
        Self {
            held: HashSet::new(),
            pressed: HashSet::new(),
            released: HashSet::new(),
            repeated: HashSet::new(),
        }
    }
}

impl<T: Copy + Eq + Hash> Buttons<T> {
    /// Holds `button`, and returns whether that pressed it: whether it wasn't held already.
    fn down(&mut self, button: T) -> bool {
        let pressed = self.held.insert(button);
        if pressed {
            self.pressed.insert(button);
        }
        pressed
    }

    /// Repeats `button` if it's held, or else presses it, returning whether it did.
    fn repeat(&mut self, button: T) -> bool {
        if self.held.contains(&button) {
            self.repeated.insert(button);
            false
        } else {
            self.down(button)
        }
    }

    fn up(&mut self, button: T) {
        if self.held.remove(&button) {
            self.released.insert(button);
        }
    }

    fn release_all(&mut self) {
        self.released.extend(self.held.drain());
    }

    fn end_frame(&mut self) {
        self.pressed.clear();
        self.released.clear();
        self.repeated.clear();
    }
}

/// A mouse button.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum MouseButton {
    Left,
    Right,
    Middle,
    Back,
    Forward,
}

impl MouseButton {
    /// Every button, with its name and its name as a [`Control`].
    pub(crate) const ALL: [(&'static str, &'static str, Self); 5] = [
        ("Left", "MouseLeft", Self::Left),
        ("Right", "MouseRight", Self::Right),
        ("Middle", "MouseMiddle", Self::Middle),
        ("Back", "MouseBack", Self::Back),
        ("Forward", "MouseForward", Self::Forward),
    ];

    /// The button's name as a [`Control`], such as `"MouseLeft"`: with `Mouse` before it, since
    /// `Left` and `Right` are the arrow keys.
    pub fn control_name(self) -> &'static str {
        Self::ALL[self as usize].1
    }

    pub(crate) fn from_winit(button: winit::event::MouseButton) -> Option<Self> {
        use winit::event::MouseButton as Winit;
        match button {
            Winit::Left => Some(Self::Left),
            Winit::Right => Some(Self::Right),
            Winit::Middle => Some(Self::Middle),
            Winit::Back => Some(Self::Back),
            Winit::Forward => Some(Self::Forward),
            Winit::Other(_) => None,
        }
    }

    /// The button as winit has it, for telling egui of it.
    #[cfg(feature = "egui")]
    pub(crate) fn to_winit(self) -> winit::event::MouseButton {
        use winit::event::MouseButton as Winit;
        match self {
            Self::Left => Winit::Left,
            Self::Right => Winit::Right,
            Self::Middle => Winit::Middle,
            Self::Back => Winit::Back,
            Self::Forward => Winit::Forward,
        }
    }
}

/// Parses a button name such as `"left"`, ignoring case.
impl FromStr for MouseButton {
    type Err = ParseInputError;

    fn from_str(name: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|(candidate, _, _)| name.eq_ignore_ascii_case(candidate))
            .map(|(_, _, button)| button)
            .ok_or_else(|| ParseInputError(format!("unknown mouse button `{name}`")))
    }
}

/// A gamepad button, or a direction of one of its sticks, named for where it is on the gamepad,
/// in the layout of an Xbox controller, whatever the gamepad.
///
/// The four face buttons are named for the compass: [`South`](Self::South) is the bottom one (A
/// on an Xbox controller, Cross on a PlayStation's, B on a Nintendo's), [`East`](Self::East) the
/// right, [`West`](Self::West) the left and [`North`](Self::North) the top.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum GamepadButton {
    South,
    East,
    West,
    North,
    /// The bumper above the left trigger (LB, L1).
    LeftShoulder,
    /// The bumper above the right trigger (RB, R1).
    RightShoulder,
    /// The left trigger (LT, L2), which can be pushed part of the way.
    LeftTrigger,
    /// The right trigger (RT, R2), which can be pushed part of the way.
    RightTrigger,
    /// The button left of the middle (View, Share, Minus).
    Select,
    /// The button right of the middle (Menu, Options, Plus).
    Start,
    /// The button in the middle, such as the Xbox or PS button, which the system often takes for
    /// itself.
    Guide,
    /// Pressing the left stick in.
    LeftThumb,
    /// Pressing the right stick in.
    RightThumb,
    DPadUp,
    DPadDown,
    DPadLeft,
    DPadRight,
    LeftStickUp,
    LeftStickDown,
    LeftStickLeft,
    LeftStickRight,
    RightStickUp,
    RightStickDown,
    RightStickLeft,
    RightStickRight,
}

impl GamepadButton {
    /// Every button, in order, with its name.
    const ALL: [(&'static str, Self); 25] = [
        ("South", Self::South),
        ("East", Self::East),
        ("West", Self::West),
        ("North", Self::North),
        ("LeftShoulder", Self::LeftShoulder),
        ("RightShoulder", Self::RightShoulder),
        ("LeftTrigger", Self::LeftTrigger),
        ("RightTrigger", Self::RightTrigger),
        ("Select", Self::Select),
        ("Start", Self::Start),
        ("Guide", Self::Guide),
        ("LeftThumb", Self::LeftThumb),
        ("RightThumb", Self::RightThumb),
        ("DPadUp", Self::DPadUp),
        ("DPadDown", Self::DPadDown),
        ("DPadLeft", Self::DPadLeft),
        ("DPadRight", Self::DPadRight),
        ("LeftStickUp", Self::LeftStickUp),
        ("LeftStickDown", Self::LeftStickDown),
        ("LeftStickLeft", Self::LeftStickLeft),
        ("LeftStickRight", Self::LeftStickRight),
        ("RightStickUp", Self::RightStickUp),
        ("RightStickDown", Self::RightStickDown),
        ("RightStickLeft", Self::RightStickLeft),
        ("RightStickRight", Self::RightStickRight),
    ];

    /// The button's name, as written here, such as `"South"` or `"LeftStickUp"`, which
    /// [parsing](GamepadButton::from_str) reads back.
    pub fn name(self) -> &'static str {
        Self::ALL[self as usize].0
    }

    /// The stick and axis this is a direction along, and which way along it (`-1` or `1`), if
    /// it's a stick's direction.
    fn stick_direction(self) -> Option<(Stick, Axis, f32)> {
        Some(match self {
            Self::LeftStickUp => (Stick::Left, Axis::Y, -1.0),
            Self::LeftStickDown => (Stick::Left, Axis::Y, 1.0),
            Self::LeftStickLeft => (Stick::Left, Axis::X, -1.0),
            Self::LeftStickRight => (Stick::Left, Axis::X, 1.0),
            Self::RightStickUp => (Stick::Right, Axis::Y, -1.0),
            Self::RightStickDown => (Stick::Right, Axis::Y, 1.0),
            Self::RightStickLeft => (Stick::Right, Axis::X, -1.0),
            Self::RightStickRight => (Stick::Right, Axis::X, 1.0),
            _ => return None,
        })
    }
}

/// Parses a button's name, as written in [`GamepadButton`] (such as `"South"` or
/// `"LeftStickUp"`), ignoring case.
impl FromStr for GamepadButton {
    type Err = ParseInputError;

    fn from_str(name: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|(candidate, _)| name.eq_ignore_ascii_case(candidate))
            .map(|(_, button)| button)
            .ok_or_else(|| ParseInputError(format!("unknown gamepad button `{name}`")))
    }
}

/// One of a gamepad's two sticks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Stick {
    Left,
    Right,
}

impl Stick {
    /// Its directions: up, down, left and right.
    fn directions(self) -> [GamepadButton; 4] {
        use GamepadButton as B;
        match self {
            Self::Left => [
                B::LeftStickUp,
                B::LeftStickDown,
                B::LeftStickLeft,
                B::LeftStickRight,
            ],
            Self::Right => [
                B::RightStickUp,
                B::RightStickDown,
                B::RightStickLeft,
                B::RightStickRight,
            ],
        }
    }
}

/// Parses `"left"` or `"right"`, ignoring case.
impl FromStr for Stick {
    type Err = ParseInputError;

    fn from_str(name: &str) -> Result<Self, Self::Err> {
        [("Left", Self::Left), ("Right", Self::Right)]
            .into_iter()
            .find(|(candidate, _)| name.eq_ignore_ascii_case(candidate))
            .map(|(_, stick)| stick)
            .ok_or_else(|| ParseInputError(format!("unknown stick `{name}`")))
    }
}

/// An axis of a stick: `X` grows to the right and `Y` downward, as canvas pixels do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Axis {
    X,
    Y,
}

/// What an action can be bound to: a key, a mouse button, or a gamepad's button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Control {
    Key(Key),
    Mouse(MouseButton),
    Button(GamepadButton),
}

impl Control {
    /// The key's name, the gamepad button's, or the mouse button's
    /// [as a control](MouseButton::control_name), such as `"MouseLeft"`, which
    /// [parsing](Control::from_str) reads back.
    pub fn name(self) -> &'static str {
        match self {
            Self::Key(key) => key.name(),
            Self::Mouse(button) => button.control_name(),
            Self::Button(button) => button.name(),
        }
    }
}

impl From<Key> for Control {
    fn from(key: Key) -> Self {
        Self::Key(key)
    }
}

impl From<MouseButton> for Control {
    fn from(button: MouseButton) -> Self {
        Self::Mouse(button)
    }
}

impl From<GamepadButton> for Control {
    fn from(button: GamepadButton) -> Self {
        Self::Button(button)
    }
}

/// Parses a key's name, a gamepad button's, or a mouse button's
/// [as a control](MouseButton::control_name), such as `"MouseLeft"`, ignoring case. No name is
/// two of them: `"Left"` is the arrow key.
impl FromStr for Control {
    type Err = ParseInputError;

    fn from_str(name: &str) -> Result<Self, Self::Err> {
        let mouse = || {
            MouseButton::ALL
                .into_iter()
                .find(|(_, candidate, _)| name.eq_ignore_ascii_case(candidate))
                .map(|(_, _, button)| Self::Mouse(button))
        };
        name.parse()
            .map(Self::Key)
            .or_else(|_| name.parse().map(Self::Button))
            .ok()
            .or_else(mouse)
            .ok_or_else(|| {
                ParseInputError(format!(
                    "unknown key, mouse button or gamepad button `{name}`"
                ))
            })
    }
}

/// An unrecognized key or button name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParseInputError(String);

impl fmt::Display for ParseInputError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ParseInputError {}

macro_rules! keys {
    ($($key:ident => $code:ident,)*) => {
        /// A physical key, named after the key in the same position on a US QWERTY keyboard.
        ///
        /// Keys are identified by position rather than by the character they type, so `W`, `A`,
        /// `S` and `D` stay in the same place on every keyboard layout (on AZERTY, `Key::W` is the
        /// key labelled Z).
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        #[non_exhaustive]
        pub enum Key {
            $($key,)*
        }

        impl Key {
            /// Every key's name.
            #[cfg(test)]
            const NAMES: &'static [&'static str] = &[$(stringify!($key),)*];

            /// The key's name, as written here, such as `"Up"` or `"Digit1"`, which
            /// [parsing](Key::from_str) reads back.
            pub fn name(self) -> &'static str {
                match self {
                    $(Self::$key => stringify!($key),)*
                }
            }

            /// The engine's key for a winit key code, if it has one.
            pub(crate) fn from_winit(code: KeyCode) -> Option<Self> {
                match code {
                    $(KeyCode::$code => Some(Self::$key),)*
                    _ => None,
                }
            }
        }

        /// Parses a key's name, as written in [`Key`] (such as `"Up"` or `"Digit1"`), ignoring
        /// case.
        impl FromStr for Key {
            type Err = ParseInputError;

            fn from_str(name: &str) -> Result<Self, Self::Err> {
                $(if name.eq_ignore_ascii_case(stringify!($key)) {
                    return Ok(Self::$key);
                })*
                Err(ParseInputError(format!("unknown key `{name}`")))
            }
        }
    };
}

keys! {
    A => KeyA, B => KeyB, C => KeyC, D => KeyD, E => KeyE, F => KeyF, G => KeyG, H => KeyH,
    I => KeyI, J => KeyJ, K => KeyK, L => KeyL, M => KeyM, N => KeyN, O => KeyO, P => KeyP,
    Q => KeyQ, R => KeyR, S => KeyS, T => KeyT, U => KeyU, V => KeyV, W => KeyW, X => KeyX,
    Y => KeyY, Z => KeyZ,
    Digit0 => Digit0, Digit1 => Digit1, Digit2 => Digit2, Digit3 => Digit3, Digit4 => Digit4,
    Digit5 => Digit5, Digit6 => Digit6, Digit7 => Digit7, Digit8 => Digit8, Digit9 => Digit9,
    Up => ArrowUp, Down => ArrowDown, Left => ArrowLeft, Right => ArrowRight,
    Space => Space, Enter => Enter, Escape => Escape, Tab => Tab, Backspace => Backspace,
    LeftShift => ShiftLeft, RightShift => ShiftRight,
    LeftControl => ControlLeft, RightControl => ControlRight,
    LeftAlt => AltLeft, RightAlt => AltRight,
    Insert => Insert, Delete => Delete, Home => Home, End => End,
    PageUp => PageUp, PageDown => PageDown,
    Minus => Minus, Equal => Equal, Comma => Comma, Period => Period, Slash => Slash,
    Semicolon => Semicolon, Quote => Quote, Backquote => Backquote, Backslash => Backslash,
    LeftBracket => BracketLeft, RightBracket => BracketRight,
    F1 => F1, F2 => F2, F3 => F3, F4 => F4, F5 => F5, F6 => F6,
    F7 => F7, F8 => F8, F9 => F9, F10 => F10, F11 => F11, F12 => F12,
    Numpad0 => Numpad0, Numpad1 => Numpad1, Numpad2 => Numpad2, Numpad3 => Numpad3,
    Numpad4 => Numpad4, Numpad5 => Numpad5, Numpad6 => Numpad6, Numpad7 => Numpad7,
    Numpad8 => Numpad8, Numpad9 => Numpad9, NumpadEnter => NumpadEnter,
}

impl Key {
    /// What the key types on a US keyboard, with Shift held or not, if it types text.
    #[rustfmt::skip]
    pub(crate) fn us_text(self, shift: bool) -> Option<char> {
        use Key as K;
        let (plain, shifted) = match self {
            K::A => ('a', 'A'), K::B => ('b', 'B'), K::C => ('c', 'C'), K::D => ('d', 'D'),
            K::E => ('e', 'E'), K::F => ('f', 'F'), K::G => ('g', 'G'), K::H => ('h', 'H'),
            K::I => ('i', 'I'), K::J => ('j', 'J'), K::K => ('k', 'K'), K::L => ('l', 'L'),
            K::M => ('m', 'M'), K::N => ('n', 'N'), K::O => ('o', 'O'), K::P => ('p', 'P'),
            K::Q => ('q', 'Q'), K::R => ('r', 'R'), K::S => ('s', 'S'), K::T => ('t', 'T'),
            K::U => ('u', 'U'), K::V => ('v', 'V'), K::W => ('w', 'W'), K::X => ('x', 'X'),
            K::Y => ('y', 'Y'), K::Z => ('z', 'Z'),
            K::Digit0 => ('0', ')'), K::Digit1 => ('1', '!'), K::Digit2 => ('2', '@'),
            K::Digit3 => ('3', '#'), K::Digit4 => ('4', '$'), K::Digit5 => ('5', '%'),
            K::Digit6 => ('6', '^'), K::Digit7 => ('7', '&'), K::Digit8 => ('8', '*'),
            K::Digit9 => ('9', '('),
            K::Space => (' ', ' '),
            K::Minus => ('-', '_'), K::Equal => ('=', '+'), K::Comma => (',', '<'),
            K::Period => ('.', '>'), K::Slash => ('/', '?'), K::Semicolon => (';', ':'),
            K::Quote => ('\'', '"'), K::Backquote => ('`', '~'), K::Backslash => ('\\', '|'),
            K::LeftBracket => ('[', '{'), K::RightBracket => (']', '}'),
            K::Numpad0 => ('0', '0'), K::Numpad1 => ('1', '1'), K::Numpad2 => ('2', '2'),
            K::Numpad3 => ('3', '3'), K::Numpad4 => ('4', '4'), K::Numpad5 => ('5', '5'),
            K::Numpad6 => ('6', '6'), K::Numpad7 => ('7', '7'), K::Numpad8 => ('8', '8'),
            K::Numpad9 => ('9', '9'),
            _ => return None,
        };
        Some(if shift { shifted } else { plain })
    }

    /// What a press of the key is named for shortcuts by where it is, as [`KeyPress::key_name`]
    /// names it: `"1"` for [`Key::Digit1`] and [`Key::Numpad1`] alike. Modifiers have none.
    pub(crate) fn shortcut_name(self) -> Option<&'static str> {
        KeyPress::key_name(self.name())
    }
}

/// A key pressed, for a game's keyboard shortcuts, from [`Input::key_presses`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyPress {
    /// The key's name, as [`KeyPress::key_name`] gives names: such as `"A"`, `"1"`, `"Minus"`,
    /// `"F1"` or `"Enter"`.
    pub key: &'static str,
    /// Whether Control was held as it was pressed.
    pub ctrl: bool,
    /// Whether Alt was held as it was pressed.
    pub alt: bool,
    /// Whether Shift was held as it was pressed.
    pub shift: bool,
}

impl KeyPress {
    /// The name a press of the key named `name` has, if a press can have it, for a game reading
    /// shortcuts it saved, or that were written by hand: `name` may be that name, or another the
    /// key goes by, such as `"Digit1"` or `"Numpad1"` for `"1"`, `"Esc"` for `"Escape"` or
    /// `"Equal"` for `"Equals"`, or a character it types, such as `"-"` for `"Minus"`. Case is
    /// ignored, and letters are named in capitals.
    ///
    /// Presses are named as egui names keys, and every [`Key`] but the modifiers is another name
    /// of one of them.
    pub fn key_name(name: &str) -> Option<&'static str> {
        if let [letter] = name
            .strip_prefix("Key")
            .filter(|letter| letter.len() == 1)
            .unwrap_or(name)
            .as_bytes()
            && letter.is_ascii_alphabetic()
        {
            return Some(LETTERS[usize::from(letter.to_ascii_uppercase() - b'A')]);
        }
        KEY_NAMES
            .iter()
            .find(|(key, others)| {
                key.eq_ignore_ascii_case(name)
                    || others.iter().any(|other| other.eq_ignore_ascii_case(name))
            })
            .map(|&(key, _)| key)
    }
}

/// The letters, as presses name them.
#[rustfmt::skip]
const LETTERS: [&str; 26] = [
    "A", "B", "C", "D", "E", "F", "G", "H", "I", "J", "K", "L", "M", "N", "O", "P", "Q", "R", "S",
    "T", "U", "V", "W", "X", "Y", "Z",
];

/// The names presses have but the letters', each with the other names it goes by: egui's, and
/// the engine's own for the keys that type them.
#[rustfmt::skip]
const KEY_NAMES: &[(&str, &[&str])] = &[
    ("Up", &["ArrowUp", "⏶"]), ("Down", &["ArrowDown", "⏷"]),
    ("Left", &["ArrowLeft", "⏴"]), ("Right", &["ArrowRight", "⏵"]),
    ("Escape", &["Esc"]), ("Tab", &[]), ("Backspace", &[]),
    ("Enter", &["Return", "NumpadEnter"]),
    ("Insert", &[]), ("Delete", &[]), ("Home", &[]), ("End", &[]),
    ("PageUp", &[]), ("PageDown", &[]),
    ("Space", &[" "]), ("Colon", &[":"]), ("Comma", &[",", "NumpadComma"]),
    ("Minus", &["-", "−", "NumpadSubtract"]), ("Period", &[".", "NumpadDecimal"]),
    ("Plus", &["+", "NumpadAdd"]), ("Equals", &["=", "Equal", "NumpadEqual"]),
    ("Semicolon", &[";"]), ("Backslash", &["\\"]), ("Slash", &["/", "NumpadDivide"]),
    ("Pipe", &["|"]), ("Questionmark", &["?"]), ("Exclamationmark", &["!"]),
    ("OpenBracket", &["[", "BracketLeft", "LeftBracket"]),
    ("CloseBracket", &["]", "BracketRight", "RightBracket"]),
    ("OpenCurlyBracket", &["{"]), ("CloseCurlyBracket", &["}"]),
    ("Backtick", &["`", "Backquote", "Grave"]), ("Quote", &["'"]),
    ("0", &["Digit0", "Numpad0"]), ("1", &["Digit1", "Numpad1"]),
    ("2", &["Digit2", "Numpad2"]), ("3", &["Digit3", "Numpad3"]),
    ("4", &["Digit4", "Numpad4"]), ("5", &["Digit5", "Numpad5"]),
    ("6", &["Digit6", "Numpad6"]), ("7", &["Digit7", "Numpad7"]),
    ("8", &["Digit8", "Numpad8"]), ("9", &["Digit9", "Numpad9"]),
    ("F1", &[]), ("F2", &[]), ("F3", &[]), ("F4", &[]), ("F5", &[]), ("F6", &[]),
    ("F7", &[]), ("F8", &[]), ("F9", &[]), ("F10", &[]), ("F11", &[]), ("F12", &[]),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn press_is_held_until_released_but_pressed_for_one_frame() {
        let mut input = Input::new();
        input.key_down(Key::W);
        assert!(input.key_pressed(Key::W) && input.key_held(Key::W));

        input.end_frame();
        assert!(!input.key_pressed(Key::W) && input.key_held(Key::W));

        input.key_up(Key::W);
        assert!(input.key_released(Key::W) && !input.key_held(Key::W));

        input.end_frame();
        assert!(!input.key_released(Key::W));
    }

    #[test]
    fn key_repeat_repeats_without_pressing_again() {
        let mut input = Input::new();
        input.bind("step", [Key::L]);
        input.key_down(Key::L);
        assert!(input.key_pressed(Key::L) && !input.key_repeated(Key::L));
        assert!(input.pressed("step") && !input.repeated("step"));

        input.end_frame();
        input.key_repeat(Key::L);
        assert!(!input.key_pressed(Key::L) && input.key_held(Key::L));
        assert!(input.key_repeated(Key::L) && input.repeated("step"));
        assert!(!input.pressed("step"));

        input.end_frame();
        assert!(!input.key_repeated(Key::L), "a repeat lasts one frame");
        // A second press of a held key is no press at all.
        input.key_down(Key::L);
        assert!(!input.key_pressed(Key::L) && !input.key_repeated(Key::L));
    }

    #[test]
    fn repeat_of_a_key_not_held_presses_it() {
        let mut input = Input::new();
        input.key_repeat(Key::W);
        assert!(input.key_pressed(Key::W) && input.key_held(Key::W));
        assert!(!input.key_repeated(Key::W));
    }

    #[test]
    fn typed_text_lasts_until_an_update_has_seen_it() {
        let mut input = Input::new();
        input.type_text(">");
        input.type_text("é\r\u{8}\u{f728}?");
        assert_eq!(
            input.text(),
            ">é?",
            "control and private characters aren't text"
        );
        input.end_frame();
        assert_eq!(input.text(), "");
    }

    #[test]
    fn compositions_last_while_the_game_takes_an_input_method() {
        let mut input = Input::new();
        input.compose("に");
        assert_eq!(input.composition(), "", "the game takes no input method");
        input.set_input_method(Some(Rect::new(0.0, 0.0, 10.0, 10.0)));
        input.compose("に");
        input.end_frame();
        assert_eq!(input.composition(), "に", "it lasts until it's done");
        input.type_text("日本");
        assert_eq!((input.text(), input.composition()), ("日本", ""));
        input.compose("ご");
        input.set_input_method(None);
        assert_eq!(input.composition(), "");
    }

    #[test]
    fn key_presses_last_until_an_update_has_seen_them() {
        let mut input = Input::new();
        let press = KeyPress {
            key: "S",
            ctrl: true,
            alt: false,
            shift: false,
        };
        input.press_key(press);
        assert_eq!(input.key_presses(), [press]);
        input.end_frame();
        assert!(input.key_presses().is_empty());
        input.press_key(press);
        input.lose_focus();
        assert!(input.key_presses().is_empty(), "losing focus drops them");
    }

    #[test]
    fn every_key_but_the_modifiers_names_a_press() {
        for name in Key::NAMES {
            let key: Key = name.parse().unwrap();
            let modifier = matches!(
                key,
                Key::LeftShift
                    | Key::RightShift
                    | Key::LeftControl
                    | Key::RightControl
                    | Key::LeftAlt
                    | Key::RightAlt
            );
            let shortcut = key.shortcut_name();
            assert_eq!(shortcut.is_none(), modifier, "{name}");
            if let Some(shortcut) = shortcut {
                assert_eq!(KeyPress::key_name(shortcut), Some(shortcut), "{name}");
            }
        }
        assert_eq!(KeyPress::key_name("q"), Some("Q"));
        assert_eq!(KeyPress::key_name("KeyQ"), Some("Q"));
        assert_eq!(KeyPress::key_name("pageup"), Some("PageUp"));
        assert_eq!(KeyPress::key_name("Key"), None);
        assert_eq!(KeyPress::key_name(""), None);
    }

    /// Presses are named as egui names keys.
    #[cfg(feature = "egui")]
    #[test]
    fn presses_are_named_as_egui_names_keys() {
        for name in Key::NAMES {
            let key: Key = name.parse().unwrap();
            let egui = crate::gui::egui_key(key).map(egui::Key::name);
            assert_eq!(key.shortcut_name(), egui, "{name}");
        }
        for &(key, others) in KEY_NAMES {
            assert_eq!(egui::Key::from_name(key).map(egui::Key::name), Some(key));
            // The engine's own names for the brackets are its alone.
            for &other in others {
                if let Some(egui) = egui::Key::from_name(other) {
                    assert_eq!(egui.name(), key, "{other}");
                }
            }
        }
        for letter in LETTERS {
            assert_eq!(
                egui::Key::from_name(letter).map(egui::Key::name),
                Some(letter)
            );
            assert_eq!(KeyPress::key_name(&letter.to_lowercase()), Some(letter));
        }
    }

    #[test]
    fn keys_type_as_on_a_us_keyboard() {
        assert_eq!(Key::L.us_text(false), Some('l'));
        assert_eq!(Key::Period.us_text(true), Some('>'));
        assert_eq!(Key::Slash.us_text(true), Some('?'));
        assert_eq!(Key::Enter.us_text(false), None);
        assert_eq!(Key::LeftShift.us_text(true), None);
    }

    #[test]
    fn gamepad_buttons_never_repeat() {
        let mut input = Input::new();
        input.connect_gamepad(1, "Pad".into());
        input.bind("left", [GamepadButton::DPadLeft]);
        input.set_gamepad_button(1, GamepadButton::DPadLeft, 1.0);
        input.end_frame();
        input.set_gamepad_button(1, GamepadButton::DPadLeft, 1.0);
        assert!(input.held("left") && !input.repeated("left"));
    }

    #[test]
    fn tap_between_frames_is_pressed_and_released() {
        let mut input = Input::new();
        input.key_down(Key::Enter);
        input.key_up(Key::Enter);
        assert!(input.key_pressed(Key::Enter));
        assert!(input.key_released(Key::Enter));
        assert!(!input.key_held(Key::Enter));
    }

    #[test]
    fn release_without_press_is_ignored() {
        let mut input = Input::new();
        input.key_up(Key::A);
        assert!(!input.key_released(Key::A));
    }

    #[test]
    fn losing_focus_releases_held_keys_and_buttons_for_one_update() {
        let mut input = Input::new();
        input.connect_gamepad(1, "Pad".into());
        input.key_down(Key::LeftAlt);
        input.key_down(Key::Tab);
        input.mouse_down(MouseButton::Left);
        input.set_gamepad_button(1, GamepadButton::South, 1.0);
        input.set_gamepad_axis(1, Stick::Left, Axis::X, 1.0);
        input.end_frame();
        assert!(!input.focus_lost());
        input.lose_focus();
        assert!(input.focus_lost());
        assert!(input.key_released(Key::LeftAlt) && input.key_released(Key::Tab));
        assert!(!input.key_held(Key::LeftAlt) && !input.key_held(Key::Tab));
        assert!(input.mouse_released(MouseButton::Left));
        assert!(!input.mouse_held(MouseButton::Left));
        let gamepad = input.gamepad(1).unwrap();
        assert!(gamepad.released(GamepadButton::South) && !gamepad.held(GamepadButton::South));
        assert!(gamepad.released(GamepadButton::LeftStickRight));
        assert_eq!(gamepad.strength(GamepadButton::LeftStickRight), 0.0);
        input.end_frame();
        assert!(!input.focus_lost());
        assert!(!input.mouse_released(MouseButton::Left));
    }

    #[test]
    fn mouse_buttons_track_like_keys() {
        let mut input = Input::new();
        input.mouse_down(MouseButton::Right);
        assert!(input.mouse_pressed(MouseButton::Right) && input.mouse_held(MouseButton::Right));
        input.end_frame();
        input.mouse_up(MouseButton::Right);
        assert!(input.mouse_released(MouseButton::Right));
        assert!(!input.focus_lost());
        assert!(!input.mouse_held(MouseButton::Right));
    }

    #[test]
    fn actions_follow_any_bound_key() {
        let mut input = Input::new();
        input.bind("up", [Key::Up, Key::W]);
        input.key_down(Key::W);
        assert!(input.pressed("up") && input.held("up"));
        assert!(!input.held("down"), "unbound actions are never held");

        input.end_frame();
        input.key_up(Key::W);
        assert!(input.released("up") && !input.held("up"));
    }

    #[test]
    fn rebinding_replaces_keys() {
        let mut input = Input::new();
        input.bind("confirm", [Key::Enter]);
        input.bind("confirm", [Key::Space]);
        input.key_down(Key::Enter);
        assert!(!input.held("confirm"));
        input.key_down(Key::Space);
        assert!(input.held("confirm"));
    }

    #[test]
    fn gamepads_number_from_one_and_keep_their_number() {
        let mut input = Input::new();
        assert!(input.gamepad(0).is_none() && input.gamepad(1).is_none());
        input.connect_gamepad(1, "First".into());
        input.connect_gamepad(2, "Second".into());
        input.set_gamepad_button(1, GamepadButton::East, 1.0);
        input.end_frame();

        input.disconnect_gamepad(1);
        let first = input.gamepad(1).unwrap();
        assert!(!first.is_connected() && first.released(GamepadButton::East));
        let connected: Vec<u32> = input.gamepads().map(|(number, _)| number).collect();
        assert_eq!(connected, [2]);

        input.connect_gamepad(1, "First".into());
        assert_eq!(input.gamepad(1).unwrap().name(), "First");
        assert_eq!(input.gamepads().count(), 2);
    }

    #[test]
    fn actions_follow_bound_buttons_on_any_gamepad_or_one() {
        let mut input = Input::new();
        input.connect_gamepad(1, "One".into());
        input.connect_gamepad(2, "Two".into());
        input.bind(
            "jump",
            [Control::Key(Key::Space), GamepadButton::South.into()],
        );
        input.bind_gamepad("p2_jump", 2, [GamepadButton::South]);

        input.set_gamepad_button(1, GamepadButton::South, 1.0);
        assert!(input.pressed("jump") && input.held("jump"));
        assert!(!input.held("p2_jump"), "only gamepad 2's buttons count");

        input.set_gamepad_button(2, GamepadButton::South, 1.0);
        assert!(input.pressed("p2_jump"));
        input.end_frame();
        input.set_gamepad_button(2, GamepadButton::South, 0.0);
        assert!(input.released("p2_jump") && !input.held("p2_jump"));
        assert!(input.held("jump"), "gamepad 1 still holds it");
    }

    #[test]
    fn analog_buttons_hold_past_halfway_and_release_below_less() {
        let mut input = Input::new();
        input.connect_gamepad(1, "Pad".into());
        input.bind("shield", [GamepadButton::RightTrigger]);
        input.set_gamepad_button(1, GamepadButton::RightTrigger, 0.3);
        assert!(!input.held("shield"));
        assert_eq!(input.strength("shield"), 0.3);
        input.set_gamepad_button(1, GamepadButton::RightTrigger, 0.5);
        assert!(input.pressed("shield"));
        input.end_frame();
        input.set_gamepad_button(1, GamepadButton::RightTrigger, 0.45);
        assert!(
            input.held("shield"),
            "it stays held until it falls below 0.4"
        );
        input.set_gamepad_button(1, GamepadButton::RightTrigger, 0.39);
        assert!(input.released("shield") && !input.held("shield"));
    }

    #[test]
    fn sticks_count_from_their_dead_zone_to_near_their_edge() {
        let mut input = Input::new();
        input.connect_gamepad(1, "Pad".into());
        let strength = |input: &Input, button| input.gamepad(1).unwrap().strength(button);

        input.set_gamepad_axis(1, Stick::Left, Axis::X, 0.1);
        assert_eq!(strength(&input, GamepadButton::LeftStickRight), 0.0);
        input.set_gamepad_axis(1, Stick::Left, Axis::X, 0.55);
        assert!((strength(&input, GamepadButton::LeftStickRight) - 0.5).abs() < 1e-6);
        input.set_gamepad_axis(1, Stick::Left, Axis::X, 0.97);
        assert_eq!(strength(&input, GamepadButton::LeftStickRight), 1.0);
        assert_eq!(strength(&input, GamepadButton::LeftStickLeft), 0.0);

        // Up and to the left, as far as it goes: both directions are held, a little over 0.7.
        input.set_gamepad_axis(1, Stick::Left, Axis::X, -0.7);
        input.set_gamepad_axis(1, Stick::Left, Axis::Y, -0.7);
        let gamepad = input.gamepad(1).unwrap();
        assert!(gamepad.held(GamepadButton::LeftStickUp));
        assert!(gamepad.held(GamepadButton::LeftStickLeft));
        assert!(!gamepad.held(GamepadButton::LeftStickRight));
        let up = gamepad.strength(GamepadButton::LeftStickUp);
        assert!((up - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-6, "{up}");
    }

    #[test]
    fn axes_combine_two_actions() {
        let mut input = Input::new();
        input.connect_gamepad(1, "Pad".into());
        input.bind(
            "left",
            [Control::Key(Key::A), GamepadButton::LeftStickLeft.into()],
        );
        input.bind(
            "right",
            [Control::Key(Key::D), GamepadButton::LeftStickRight.into()],
        );
        assert_eq!(input.axis("left", "right"), 0.0);
        input.key_down(Key::A);
        assert_eq!(input.axis("left", "right"), -1.0);
        input.key_up(Key::A);
        input.set_gamepad_axis(1, Stick::Left, Axis::X, 0.55);
        assert!((input.axis("left", "right") - 0.5).abs() < 1e-6);
    }

    #[test]
    fn stick_directions_push_the_stick() {
        let mut input = Input::new();
        input.connect_gamepad(1, "Pad".into());
        input.set_gamepad_button(1, GamepadButton::RightStickDown, 1.0);
        let gamepad = input.gamepad(1).unwrap();
        assert!(gamepad.pressed(GamepadButton::RightStickDown));
        assert_eq!(gamepad.strength(GamepadButton::RightStickDown), 1.0);

        // Letting go of the other way leaves it pushed down.
        input.set_gamepad_button(1, GamepadButton::RightStickUp, 0.0);
        assert!(
            input
                .gamepad(1)
                .unwrap()
                .held(GamepadButton::RightStickDown)
        );
        input.set_gamepad_button(1, GamepadButton::RightStickDown, 0.0);
        assert!(
            !input
                .gamepad(1)
                .unwrap()
                .held(GamepadButton::RightStickDown)
        );
    }

    #[test]
    fn winit_codes_map_by_position() {
        assert_eq!(Key::from_winit(KeyCode::KeyW), Some(Key::W));
        assert_eq!(Key::from_winit(KeyCode::ArrowLeft), Some(Key::Left));
        assert_eq!(Key::from_winit(KeyCode::MediaPlayPause), None);
    }

    #[test]
    fn names_parse_ignoring_case() {
        assert_eq!("right".parse(), Ok(Key::Right));
        assert_eq!("DIGIT1".parse(), Ok(Key::Digit1));
        assert_eq!("LeftShift".parse(), Ok(Key::LeftShift));
        assert!("Shift".parse::<Key>().is_err());
        assert_eq!("middle".parse(), Ok(MouseButton::Middle));
        assert!("wheel".parse::<MouseButton>().is_err());
        assert_eq!("south".parse(), Ok(GamepadButton::South));
        assert_eq!("LEFTSTICKUP".parse(), Ok(GamepadButton::LeftStickUp));
        assert_eq!("Space".parse(), Ok(Control::Key(Key::Space)));
        assert_eq!(
            "dpadleft".parse(),
            Ok(Control::Button(GamepadButton::DPadLeft))
        );
        assert_eq!(
            "A".parse::<Control>(),
            Ok(Control::Key(Key::A)),
            "A is a key, not the Xbox button"
        );
        assert_eq!(
            "mouseleft".parse(),
            Ok(Control::Mouse(MouseButton::Left)),
            "a mouse button is a control by its name after `Mouse`"
        );
        assert_eq!(
            "Left".parse::<Control>(),
            Ok(Control::Key(Key::Left)),
            "Left is the arrow key, not the mouse button"
        );
        assert!("Middle".parse::<Control>().is_err());
        assert_eq!(
            "Shift".parse::<Control>().unwrap_err().to_string(),
            "unknown key, mouse button or gamepad button `Shift`"
        );
        assert_eq!("Right".parse(), Ok(Stick::Right));
    }

    #[test]
    fn no_name_is_two_kinds_of_control() {
        for name in Key::NAMES {
            assert!(name.parse::<GamepadButton>().is_err(), "{name}");
        }
        for (index, (name, button)) in GamepadButton::ALL.into_iter().enumerate() {
            assert!(name.parse::<Key>().is_err(), "{name}");
            assert_eq!(button as usize, index, "`ALL` is in order");
        }
        for (index, (_, name, button)) in MouseButton::ALL.into_iter().enumerate() {
            assert!(name.parse::<Key>().is_err(), "{name}");
            assert!(name.parse::<GamepadButton>().is_err(), "{name}");
            assert_eq!(button as usize, index, "`ALL` is in order");
        }
    }

    #[test]
    fn names_read_back_as_they_parse() {
        for name in Key::NAMES {
            let key: Key = name.parse().unwrap();
            assert_eq!(key.name(), *name);
            assert_eq!(Control::Key(key).name(), *name);
        }
        for (name, button) in GamepadButton::ALL {
            assert_eq!(button.name(), name);
            assert_eq!(name.parse(), Ok(Control::Button(button)));
        }
        for (name, control_name, button) in MouseButton::ALL {
            assert_eq!(name.parse(), Ok(button));
            assert_eq!(Control::Mouse(button).name(), control_name);
            assert_eq!(control_name.parse(), Ok(Control::Mouse(button)));
        }
    }

    #[test]
    fn actions_follow_bound_mouse_buttons() {
        let mut input = Input::new();
        input.bind(
            "fire",
            [Control::Key(Key::LeftControl), MouseButton::Left.into()],
        );
        input.mouse_down(MouseButton::Right);
        assert!(!input.held("fire"), "only the left button is bound");
        input.mouse_down(MouseButton::Left);
        assert!(input.pressed("fire") && input.held("fire"));
        assert_eq!(input.strength("fire"), 1.0);
        assert!(!input.repeated("fire"));

        input.end_frame();
        assert!(!input.pressed("fire") && input.held("fire"));
        input.mouse_up(MouseButton::Left);
        assert!(input.released("fire") && !input.held("fire"));
        assert_eq!(input.strength("fire"), 0.0);
    }

    #[test]
    fn mouse_motion_adds_up_while_captured_until_an_update_has_seen_it() {
        let mut input = Input::new();
        input.move_mouse_by([5.0, 5.0]);
        assert_eq!(input.mouse_motion(), [0.0, 0.0], "it isn't captured");

        input.set_mouse_captured(true);
        assert!(input.mouse_captured());
        input.move_mouse_by([3.0, -1.0]);
        input.move_mouse_by([0.5, 2.0]);
        assert_eq!(input.mouse_motion(), [3.5, 1.0]);
        input.end_frame();
        assert_eq!(input.mouse_motion(), [0.0, 0.0]);
        assert!(input.mouse_captured(), "it stays captured");

        input.move_mouse_by([1.0, 1.0]);
        input.set_mouse_captured(false);
        assert_eq!(
            input.mouse_motion(),
            [0.0, 0.0],
            "released, it hasn't moved"
        );
    }

    #[test]
    fn a_captured_mouse_has_no_position() {
        let mut input = Input::new();
        input.set_mouse_position(Some([4.0, 8.0]));
        input.set_mouse_captured(true);
        assert_eq!(input.mouse_position(), None);
        input.set_mouse_captured(false);
        assert_eq!(input.mouse_position(), Some([4.0, 8.0]));
    }

    #[test]
    fn a_game_starting_again_releases_a_captured_mouse() {
        let mut input = Input::new();
        input.bind("fire", [MouseButton::Left]);
        input.set_mouse_captured(true);
        input.clear_bindings();
        assert!(!input.mouse_captured());
        assert!(input.bindings("fire").is_empty());
    }

    #[test]
    fn losing_focus_releases_a_captured_mouse() {
        let mut input = Input::new();
        input.set_mouse_captured(true);
        input.move_mouse_by([2.0, 0.0]);
        input.lose_focus();
        assert!(!input.mouse_captured());
        assert_eq!(input.mouse_motion(), [0.0, 0.0]);
        input.move_mouse_by([2.0, 0.0]);
        assert_eq!(input.mouse_motion(), [0.0, 0.0], "it stays released");
    }

    #[test]
    fn the_wheel_adds_up_until_an_update_has_seen_it() {
        let mut input = Input::new();
        input.turn_wheel([0.0, 1.0]);
        input.turn_wheel([0.5, 2.0]);
        assert_eq!(input.wheel(), [0.5, 3.0]);
        input.end_frame();
        assert_eq!(input.wheel(), [0.0, 0.0]);
    }

    #[test]
    fn the_wheel_counts_winits_lines_as_notches_and_its_pixels_by_forty_points() {
        use winit::{dpi::PhysicalPosition, event::MouseScrollDelta};
        let mut input = Input::new();
        // Turned away, and tilted left, which winit's `x` has positive.
        input.turn_wheel_by(MouseScrollDelta::LineDelta(1.0, 1.0), 2.0);
        assert_eq!(input.wheel(), [-1.0, 1.0]);
        input.end_frame();
        // 120 physical pixels down a touchpad at a scale factor of 1.5 is 80 points: 2 notches.
        let pixels = PhysicalPosition::new(-60.0, -120.0);
        input.turn_wheel_by(MouseScrollDelta::PixelDelta(pixels), 1.5);
        assert_eq!(input.wheel(), [1.0, -2.0]);
    }

    #[test]
    fn pressed_controls_are_keys_and_buttons_in_the_order_pressed() {
        let mut input = Input::new();
        input.connect_gamepad(1, "Pad".into());
        input.key_down(Key::K);
        input.set_gamepad_button(1, GamepadButton::South, 1.0);
        input.set_gamepad_axis(1, Stick::Left, Axis::X, -1.0);
        // Pressed again in the same frame, and repeated: still once.
        input.key_up(Key::K);
        input.key_down(Key::K);
        input.key_repeat(Key::K);
        input.mouse_down(MouseButton::Left);
        assert_eq!(
            input.pressed_controls(),
            [
                Control::Key(Key::K),
                Control::Button(GamepadButton::South),
                Control::Button(GamepadButton::LeftStickLeft),
                Control::Mouse(MouseButton::Left),
            ]
        );

        // Held isn't pressed, nor is a repeat.
        input.end_frame();
        input.key_repeat(Key::K);
        input.set_gamepad_button(1, GamepadButton::South, 0.8);
        input.mouse_down(MouseButton::Left);
        assert!(input.pressed_controls().is_empty());

        // A repeat of a key not held presses it, as when the window gains focus.
        input.key_repeat(Key::J);
        assert_eq!(input.pressed_controls(), [Control::Key(Key::J)]);
    }

    #[test]
    fn bindings_keep_the_order_they_were_bound_in() {
        let mut input = Input::new();
        assert!(input.bindings("jump").is_empty());
        input.bind_gamepad(
            "jump",
            2,
            [
                Control::Button(GamepadButton::South),
                Control::Key(Key::Space),
                Control::Key(Key::W),
            ],
        );
        assert_eq!(
            input.bindings("jump"),
            [
                Control::Button(GamepadButton::South),
                Control::Key(Key::Space),
                Control::Key(Key::W),
            ]
        );
        assert_eq!(input.bound_gamepad("jump"), Some(2));
        input.bind("jump", [Key::Up]);
        assert_eq!(input.bindings("jump"), [Control::Key(Key::Up)]);
        assert_eq!(input.bound_gamepad("jump"), None);
    }
}
