//! Writes the nodes that ask or read the one value of a connection (TYPE-14, OPS-2,
//! ERR-12, IDX-8). Part of the hgl-rust transpiler. What is read of an `error` or of a
//! `result` is in `captures`.
//!
//! ```text
//! x == null, x != null     a node that asks whether the `Option` is there
//! a == b, a != b           a node over both, where one without a value reads as null
//! x, proved to be there    hgl_engine::Wiring::present
//! trade.month              a node that reads the property at each tick
//! ```

use std::fmt::Write as _;

use hgl_diagnostics::Location;
use hgl_lower::equality::{Equality, structural};
use hgl_lower::wire::{Operand, Read, ReadKind, Unwritten};

use super::Writer;
use super::structs::Projection;
use crate::composites::{nullable_scalar, port_type};
use crate::natives;
use crate::program::place;

/// What lowering gives for a connection that is read, or why it has none.
type Source = Result<Operand, Unwritten>;

impl Writer<'_> {
    /// The node that publishes what `reads` make of the connection `of`, and of `other`
    /// where two are compared. `Err` names a form that is not written.
    pub(super) fn read_value(
        &mut self,
        of: &Source,
        reads: &[Read],
        other: Option<&Source>,
        at: Location,
    ) -> Result<String, &'static str> {
        let [read] = reads else {
            return Err("several reads of a connection at once");
        };
        match (read.kind, other) {
            (ReadKind::Compare(equal), None) => self.null_question(of, read, equal, at),
            (ReadKind::Compare(equal), Some(other)) => {
                self.nullable_equality([of, other], read, equal)
            }
            (ReadKind::Present, None) => {
                // hgraph's node does the same: a null that the test did not admit, and a
                // value that is lost as the branch changes, leave no payload behind.
                nullable_scalar(&read.input)
                    .ok_or("the payload of a connection of this nullable type")?;
                Ok(format!("wiring.present({})", self.taken(of, at)))
            }
            (ReadKind::Property(member), None) => self.property(of, read, member, at),
            (ReadKind::Tagged, _) => Err("a connection taken as a `result`"),
            _ => Err("a read of a connection"),
        }
    }

    /// TYPE-14, FN-11. Whether what the connection holds is null, or is not for `equal`
    /// false. One that lost its value reads as null. Before its first publication nothing
    /// wakes the node.
    fn null_question(
        &mut self,
        of: &Source,
        read: &Read,
        equal: bool,
        at: Location,
    ) -> Result<String, &'static str> {
        let from = nullable_scalar(&read.input)
            .ok_or("a null question of a connection of this nullable type")?;
        let of = self.taken(of, at);
        let test = if equal { "is_none" } else { "is_some" };
        Ok(self.projection(
            &of,
            &Projection {
                name: "Null",
                from: &from,
                to: "bool",
                value: &format!("whole.{test}()"),
                lost: &format!("out.write({equal})"),
                key: test,
            },
            at,
        ))
    }

    /// OPS-2, TYPE-14. Whether two connections of one nullable type hold equal values, at
    /// each tick of either. Two nulls are equal, and one without a value reads as null.
    fn nullable_equality(
        &mut self,
        sides: [&Source; 2],
        read: &Read,
        equal: bool,
    ) -> Result<String, &'static str> {
        let from = nullable_scalar(&read.input)
            .ok_or("a comparison of two connections of this nullable type")?;
        let lowered = self.lowered;
        let asked = (read.test_candidates, read.at);
        let plan = structural(lowered.program, &lowered.instances, &read.input, asked);
        // OPS-2. Rust's own `==` is that of the payload where no program declares one.
        if !matches!(&plan, Ok(Equality::Nullable(payload)) if **payload == Equality::Plain) {
            return Err("a comparison of two connections by an `==` of the program's");
        }
        let [left, right] = sides.map(|side| self.taken(side, read.at));
        self.piece.engine.extend(natives::ENGINE);
        let at = place(lowered, self.module, read.at);
        let n = self.node_count;
        self.node_count += 1;
        let sign = if equal { "==" } else { "!=" };
        let _ = writeln!(
            self.nodes,
            "    stored! {{ struct Compared{n} {{}} }}
    impl Piece for Compared{n} {{
        const DESC: &'static NodeDesc = &NodeDesc {{ name: \"compared\", at: {at} }};
        type Consts = ();
        type In = ({from}, {from});
        type Out = bool;
        fn init(_: &Self::Consts) -> Result<Self, Fault> {{ Ok(Self {{}}) }}
        fn run(&mut self, _: &Self::Consts, (left, right): (In<'_, {from}>, In<'_, {from}>), out: &mut Out<'_, Self::Out>, _: &mut Cx<'_>) -> Result<(), Fault> {{
            let null = None;
            out.write(left.value().unwrap_or(&null) {sign} right.value().unwrap_or(&null));
            Ok(())
        }}
    }}"
        );
        Ok(format!(
            "wiring.value_call::<Compared{n}, _, _>(\"nullable {sign}\", (), ({left}, {right}), [{left}.node(), {right}.node()], ())"
        ))
    }

    /// IDX-8, FN-6. The property `member` of a scalar, at each tick of the connection, an
    /// equal part too. It stays what it was where the connection loses its value, as the
    /// result of any lifted read does.
    fn property(
        &mut self,
        of: &Source,
        read: &Read,
        member: usize,
        at: Location,
    ) -> Result<String, &'static str> {
        const PROPERTY: &str = "a property of a connection of this type";
        let program = self.lowered.program;
        let from = port_type(program, &read.input).ok_or(PROPERTY)?;
        let to = port_type(program, &read.ty).ok_or(PROPERTY)?;
        let value = natives::property(&read.input, member, "whole").ok_or(PROPERTY)?;
        let of = self.taken(of, at);
        Ok(self.projection(
            &of,
            &Projection {
                name: "Property",
                from: &from,
                to: &to,
                value: &value,
                lost: "{}",
                key: &value,
            },
            at,
        ))
    }
}
