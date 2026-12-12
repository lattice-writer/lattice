//! The system caret's blink, for the visual editors' pages to keep.

/// How long the system's text caret shows and then hides, in milliseconds.
/// Each phase opens with AppKit's 150 ms fade, in four even steps: the on
/// phase fades the caret in and then holds it, the off phase fades it out
/// and then leaves it hidden.
pub(super) struct CaretBlink {
    pub(super) on: f64,
    pub(super) off: f64,
}

/// AppKit's caret blink when the writer has set none: the phases an
/// NSTextView's insertion indicator keeps on macOS 27, read from the opacity
/// animation on its layer, a one-second cycle.
const APPKIT: CaretBlink = CaretBlink {
    on: 650.,
    off: 350.,
};

/// The blink from the `NSTextInsertionPointBlinkPeriodOn` and `…Off`
/// defaults, in milliseconds: a phase left unset, or set to nothing usable,
/// keeps AppKit's own.
fn from_defaults(on: Option<f64>, off: Option<f64>) -> CaretBlink {
    let usable = |ms: Option<f64>| ms.filter(|ms| ms.is_finite() && *ms > 0.);
    CaretBlink {
        on: usable(on).unwrap_or(APPKIT.on),
        off: usable(off).unwrap_or(APPKIT.off),
    }
}

/// The blink the writer's defaults give, read as a page opens or the
/// settings change.
#[cfg(target_os = "macos")]
pub(super) fn system() -> CaretBlink {
    from_defaults(
        user_default_number("NSTextInsertionPointBlinkPeriodOn"),
        user_default_number("NSTextInsertionPointBlinkPeriodOff"),
    )
}

/// A number in the user's defaults, the global domain's included: `defaults
/// write -g … -float 300` stores a number and `-string 300` a string, and
/// both answer `doubleValue`.
#[cfg(target_os = "macos")]
fn user_default_number(key: &str) -> Option<f64> {
    use objc2::{
        class, msg_send,
        runtime::{AnyObject, Bool},
        sel,
    };
    use objc2_foundation::NSString;
    let key = NSString::from_str(key);
    // SAFETY: Foundation's own class and selectors; `doubleValue` is sent
    // only to an object that answers it.
    unsafe {
        let defaults: *mut AnyObject = msg_send![class!(NSUserDefaults), standardUserDefaults];
        let value: *mut AnyObject = msg_send![defaults, objectForKey: &*key];
        if value.is_null() {
            return None;
        }
        let answers: Bool = msg_send![value, respondsToSelector: sel!(doubleValue)];
        answers.as_bool().then(|| msg_send![value, doubleValue])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // The ask: the page's caret blinks as the system caret does, with the
    // writer's own blink defaults where they set them.
    #[test]
    fn each_phase_the_writer_set_is_kept_and_appkits_fills_the_rest() {
        let phases = |blink: CaretBlink| (blink.on, blink.off);
        // An NSTextView's insertion indicator on macOS 27 with neither default
        // set: a 0.65 s on and a 0.35 s off animation in a 1 s group.
        assert_eq!(phases(from_defaults(None, None)), (650., 350.));
        assert_eq!(phases(from_defaults(Some(300.), Some(700.))), (300., 700.));
        assert_eq!(phases(from_defaults(Some(250.), None)), (250., APPKIT.off));
        assert_eq!(
            phases(from_defaults(Some(0.), Some(f64::NAN))),
            (APPKIT.on, APPKIT.off)
        );
    }
}
