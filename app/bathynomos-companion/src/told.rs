//! Properties that the window reads and only this program changes.

/// Setters that tell the window of a change; the window itself only reads these properties.
macro_rules! told_to_window {
    ($object:ident: $($set:ident($field:ident: $kind:ty), $changed:ident;)+) => {
        impl $object {
            $(fn $set(mut self: Pin<&mut Self>, $field: $kind) {
                if self.$field != $field {
                    self.as_mut().rust_mut().$field = $field;
                    self.$changed();
                }
            })+
        }
    };
}

pub(crate) use told_to_window;
