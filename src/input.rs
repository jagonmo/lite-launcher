//! Qué dispositivo se está usando, para mostrar en pantalla los botones que coinciden
//! con el control (Xbox, PlayStation, Nintendo, otro) o con teclado y ratón.

use sdl2::sys::SDL_GameControllerType as T;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum InputKind {
    /// Xbox y compatibles XInput (incluye el control integrado de la ROG Ally).
    Xbox,
    PlayStation,
    /// Switch Pro / Joy-Con: el botón de abajo se llama B y el de arriba X.
    Nintendo,
    /// Otro control: letras neutras.
    Generic,
    Keyboard,
}

/// Respaldo por nombre (algunos controles llegan como "desconocido").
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

/// Tipo del control conectado en `device_index` (índice de SDL al momento de conectarse).
pub fn for_device(device_index: u32, name: &str) -> InputKind {
    // SAFETY: solo consulta el tipo de un índice; SDL devuelve UNKNOWN si no es válido.
    let t = unsafe { sdl2::sys::SDL_GameControllerTypeForIndex(device_index as i32) };
    from_type(t, name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn por_nombre() {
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
    fn por_tipo_con_respaldo() {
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
