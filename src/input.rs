//! Which device is in use, so the on-screen buttons match the controller
//! (Xbox, PlayStation, Nintendo, other) or keyboard and mouse.

use sdl2::sys::SDL_GameControllerType as T;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum InputKind {
    /// Xbox and XInput-compatible (includes the ROG Ally's built-in controller).
    Xbox,
    PlayStation,
    /// Switch Pro / Joy-Con: the bottom button is called B and the top one X.
    Nintendo,
    /// Other controller: neutral letters.
    Generic,
    Keyboard,
}

/// Fallback by name (some controllers report as "unknown").
pub fn from_name(name: &str) -> InputKind {
    let n = name.to_lowercase();
    let has = |k: &str| n.contains(k);
    if has("dualsense")
        || has("dualshock")
        || has("playstation")
        || has("ps4")
        || has("ps5")
        || has("ps3")
        || n == "wireless controller"
    {
        InputKind::PlayStation
    } else if has("nintendo") || has("switch") || has("joy-con") || has("pro controller") {
        InputKind::Nintendo
    } else if has("xbox") || has("xinput") || has("x-box") {
        InputKind::Xbox
    } else {
        InputKind::Generic
    }
}

pub fn from_type(t: T, name: &str) -> InputKind {
    match t {
        T::SDL_CONTROLLER_TYPE_XBOX360 | T::SDL_CONTROLLER_TYPE_XBOXONE => InputKind::Xbox,
        T::SDL_CONTROLLER_TYPE_PS3 | T::SDL_CONTROLLER_TYPE_PS4 | T::SDL_CONTROLLER_TYPE_PS5 => {
            InputKind::PlayStation
        }
        T::SDL_CONTROLLER_TYPE_NINTENDO_SWITCH_PRO
        | T::SDL_CONTROLLER_TYPE_NINTENDO_SWITCH_JOYCON_LEFT
        | T::SDL_CONTROLLER_TYPE_NINTENDO_SWITCH_JOYCON_RIGHT
        | T::SDL_CONTROLLER_TYPE_NINTENDO_SWITCH_JOYCON_PAIR => InputKind::Nintendo,
        _ => from_name(name),
    }
}

/// Type of the controller connected at `device_index` (SDL index at connection time).
pub fn for_device(device_index: u32, name: &str) -> InputKind {
    // SAFETY: only queries the type of an index; SDL returns UNKNOWN if it is not valid.
    let t = unsafe { sdl2::sys::SDL_GameControllerTypeForIndex(device_index as i32) };
    from_type(t, name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn by_name() {
        assert_eq!(
            from_name("DualSense Wireless Controller"),
            InputKind::PlayStation
        );
        assert_eq!(from_name("PS4 Controller"), InputKind::PlayStation);
        assert_eq!(from_name("Wireless Controller"), InputKind::PlayStation);
        assert_eq!(
            from_name("Nintendo Switch Pro Controller"),
            InputKind::Nintendo
        );
        assert_eq!(from_name("Xbox 360 Controller"), InputKind::Xbox);
        assert_eq!(from_name("XInput Controller #1"), InputKind::Xbox);
        assert_eq!(from_name("8BitDo SN30"), InputKind::Generic);
    }

    #[test]
    fn by_type_with_fallback() {
        assert_eq!(
            from_type(T::SDL_CONTROLLER_TYPE_PS5, "x"),
            InputKind::PlayStation
        );
        assert_eq!(
            from_type(T::SDL_CONTROLLER_TYPE_XBOXONE, "x"),
            InputKind::Xbox
        );
        assert_eq!(
            from_type(T::SDL_CONTROLLER_TYPE_UNKNOWN, "DualShock 4"),
            InputKind::PlayStation
        );
        assert_eq!(
            from_type(T::SDL_CONTROLLER_TYPE_UNKNOWN, "Generic USB Joystick"),
            InputKind::Generic
        );
    }
}
