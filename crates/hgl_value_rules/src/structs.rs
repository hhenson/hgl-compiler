//! Which struct a value or a connection holds, as far as its declared type
//! tells (EXPR-34, TIME-9a). The compiler's lowering and the Rust engine ask
//! it, each with its own names for the types.

/// TIME-9a.2: the struct held is abstract and leaves the answer open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnknownStruct;

impl UnknownStruct {
    /// The error of a graph whose construction needs the answer.
    pub const CODE: &'static str = "struct.unknown";
}

/// EXPR-34.8: whether what holds a `held` holds a `target`: the same struct,
/// or one that inherits from it. An abstract struct can still prove its own
/// parents. `inherits(a, b)` is whether `a` inherits from `b` at any depth,
/// and `open` whether a struct is abstract (TYPE-3).
pub fn is<T: Copy + PartialEq>(
    held: T,
    target: T,
    inherits: impl Fn(T, T) -> bool,
    open: impl Fn(T) -> bool,
) -> Result<bool, UnknownStruct> {
    if held == target || inherits(held, target) {
        return Ok(true);
    }
    // A leaf below `held` may inherit from another abstract struct too.
    if open(held) && (open(target) || inherits(target, held)) {
        return Err(UnknownStruct);
    }
    Ok(false)
}
