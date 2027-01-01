//! Sets of options that are on or off.

/// Define a set of flags: single ones with their bit number, then sets of them.
///
/// With the name of a shim function, the bits are numbers in the matching array
/// of `shim/header.c`, which translates them for WCSLIB.
macro_rules! flags {
    (
        $(#[$meta:meta])*
        pub struct $name:ident;
        $(=> $native:ident;)?
        $($(#[$doc:meta])* $flag:ident = $bit:literal,)*
        ;
        $($(#[$set_doc:meta])* $set:ident = $value:expr,)*
    ) => {
        $(#[$meta])*
        #[derive(Clone, Copy, PartialEq, Eq, Hash)]
        pub struct $name(u32);

        impl $name {
            $($(#[$doc])* pub const $flag: Self = Self(1 << $bit);)*
            $($(#[$set_doc])* pub const $set: Self = Self($value);)*

            /// Whether all flags of `other` are set.
            pub const fn contains(self, other: Self) -> bool {
                self.0 & other.0 == other.0
            }

            /// These flags without those of `other`.
            #[must_use]
            pub const fn without(self, other: Self) -> Self {
                Self(self.0 & !other.0)
            }

            $(/// The bits of WCSLIB.
            pub(crate) fn native(self) -> std::ffi::c_int {
                unsafe extern "C" {
                    fn $native(bits: std::ffi::c_uint) -> std::ffi::c_int;
                }
                // SAFETY: the shim accepts any integer.
                unsafe { $native(self.0) }
            })?
        }

        impl std::ops::BitOr for $name {
            type Output = Self;

            fn bitor(self, other: Self) -> Self {
                Self(self.0 | other.0)
            }
        }

        impl std::ops::BitOrAssign for $name {
            fn bitor_assign(&mut self, other: Self) {
                self.0 |= other.0;
            }
        }

        /// Lists the names of the flags.
        impl std::fmt::Debug for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(concat!(stringify!($name), "("))?;
                let mut separator = "";
                $(if self.contains(Self::$flag) {
                    write!(f, "{separator}{}", stringify!($flag))?;
                    separator = " | ";
                })*
                let _ = separator;
                f.write_str(")")
            }
        }
    };
}
pub(crate) use flags;
