//! The operators a body writes with a symbol, `+` or `!`, and the core
//! identities they stand for. The body tree names them first, as the head
//! of a core term; the typed tree ([`crate::hir`]) and the stages after the
//! analyser read the same enums.

/// An operator with one operand.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnaryOperator {
    /// `-`.
    Negate,
    /// `!`.
    Not,
}

/// An operator with two operands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BinaryOperator {
    /// `+`.
    Add,
    /// `-`.
    Subtract,
    /// `*`.
    Multiply,
    /// `/`: true division.
    Divide,
    /// `//`: floor division.
    FloorDivide,
    /// `%`.
    Modulo,
    /// `==`.
    Equal,
    /// `!=`.
    NotEqual,
    /// `<`.
    Less,
    /// `<=`.
    LessEqual,
    /// `>`.
    Greater,
    /// `>=`.
    GreaterEqual,
    /// `<=>`: full comparison.
    Compare,
    /// `in` (EXPR-21).
    Membership,
    /// `&&`.
    And,
    /// `||`.
    Or,
}

impl UnaryOperator {
    /// The operator as HGL writes it.
    pub fn symbol(self) -> &'static str {
        match self {
            UnaryOperator::Negate => "-",
            UnaryOperator::Not => "!",
        }
    }

    /// The operator of core's module the symbol stands for (the
    /// generics chapter: "Syntax binds these core identities").
    pub fn identity(self) -> &'static str {
        match self {
            UnaryOperator::Negate => "neg_",
            UnaryOperator::Not => "not_",
        }
    }
}

impl BinaryOperator {
    /// The operator of core's module the symbol stands for (the
    /// generics chapter: "Syntax binds these core identities").
    pub fn identity(self) -> &'static str {
        match self {
            BinaryOperator::Add => "add_",
            BinaryOperator::Subtract => "sub_",
            BinaryOperator::Multiply => "mul_",
            BinaryOperator::Divide => "div_",
            BinaryOperator::FloorDivide => "floordiv_",
            BinaryOperator::Modulo => "mod_",
            BinaryOperator::Equal => "eq_",
            BinaryOperator::NotEqual => "ne_",
            BinaryOperator::Less => "lt_",
            BinaryOperator::LessEqual => "le_",
            BinaryOperator::Greater => "gt_",
            BinaryOperator::GreaterEqual => "ge_",
            BinaryOperator::Compare => "compare_",
            BinaryOperator::Membership => "in_",
            BinaryOperator::And => "and_",
            BinaryOperator::Or => "or_",
        }
    }

    /// The operator as HGL writes it.
    pub fn symbol(self) -> &'static str {
        match self {
            BinaryOperator::Add => "+",
            BinaryOperator::Subtract => "-",
            BinaryOperator::Multiply => "*",
            BinaryOperator::Divide => "/",
            BinaryOperator::FloorDivide => "//",
            BinaryOperator::Modulo => "%",
            BinaryOperator::Equal => "==",
            BinaryOperator::NotEqual => "!=",
            BinaryOperator::Less => "<",
            BinaryOperator::LessEqual => "<=",
            BinaryOperator::Greater => ">",
            BinaryOperator::GreaterEqual => ">=",
            BinaryOperator::Compare => "<=>",
            BinaryOperator::Membership => "in",
            BinaryOperator::And => "&&",
            BinaryOperator::Or => "||",
        }
    }

    /// True for the operators that compare their operands.
    pub fn is_comparison(self) -> bool {
        matches!(
            self,
            BinaryOperator::Equal
                | BinaryOperator::NotEqual
                | BinaryOperator::Less
                | BinaryOperator::LessEqual
                | BinaryOperator::Greater
                | BinaryOperator::GreaterEqual
                | BinaryOperator::Compare
                | BinaryOperator::Membership
        )
    }
}
