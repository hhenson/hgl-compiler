//! Graphs nested 100 deep, as the transpiler writes them but for the format and the
//! `crate::` before a name (FN-3). Line `N + 2` of their HGL is `fn nN(x: i64) -> i64 => nM(x)`, M one less
//! than N, and `n0` gives `x`. The test `graphs_nested_100_deep_are_what_the_host_runs` of
//! `crates/hgl_rust` compares them.

use hgl_engine::{Wire, Wiring};

use super::at;

// What is written names the wiring, used or not.
#[expect(unused_variables)]
fn n0(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    x
}

fn n1(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(3)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n0(wiring, x)
    }
}

fn n2(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(4)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n1(wiring, x)
    }
}

fn n3(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(5)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n2(wiring, x)
    }
}

fn n4(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(6)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n3(wiring, x)
    }
}

fn n5(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(7)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n4(wiring, x)
    }
}

fn n6(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(8)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n5(wiring, x)
    }
}

fn n7(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(9)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n6(wiring, x)
    }
}

fn n8(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(10)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n7(wiring, x)
    }
}

fn n9(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(11)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n8(wiring, x)
    }
}

fn n10(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(12)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n9(wiring, x)
    }
}

fn n11(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(13)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n10(wiring, x)
    }
}

fn n12(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(14)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n11(wiring, x)
    }
}

fn n13(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(15)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n12(wiring, x)
    }
}

fn n14(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(16)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n13(wiring, x)
    }
}

fn n15(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(17)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n14(wiring, x)
    }
}

fn n16(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(18)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n15(wiring, x)
    }
}

fn n17(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(19)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n16(wiring, x)
    }
}

fn n18(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(20)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n17(wiring, x)
    }
}

fn n19(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(21)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n18(wiring, x)
    }
}

fn n20(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(22)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n19(wiring, x)
    }
}

fn n21(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(23)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n20(wiring, x)
    }
}

fn n22(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(24)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n21(wiring, x)
    }
}

fn n23(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(25)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n22(wiring, x)
    }
}

fn n24(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(26)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n23(wiring, x)
    }
}

fn n25(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(27)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n24(wiring, x)
    }
}

fn n26(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(28)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n25(wiring, x)
    }
}

fn n27(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(29)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n26(wiring, x)
    }
}

fn n28(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(30)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n27(wiring, x)
    }
}

fn n29(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(31)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n28(wiring, x)
    }
}

fn n30(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(32)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n29(wiring, x)
    }
}

fn n31(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(33)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n30(wiring, x)
    }
}

fn n32(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(34)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n31(wiring, x)
    }
}

fn n33(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(35)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n32(wiring, x)
    }
}

fn n34(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(36)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n33(wiring, x)
    }
}

fn n35(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(37)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n34(wiring, x)
    }
}

fn n36(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(38)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n35(wiring, x)
    }
}

fn n37(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(39)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n36(wiring, x)
    }
}

fn n38(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(40)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n37(wiring, x)
    }
}

fn n39(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(41)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n38(wiring, x)
    }
}

fn n40(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(42)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n39(wiring, x)
    }
}

fn n41(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(43)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n40(wiring, x)
    }
}

fn n42(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(44)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n41(wiring, x)
    }
}

fn n43(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(45)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n42(wiring, x)
    }
}

fn n44(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(46)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n43(wiring, x)
    }
}

fn n45(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(47)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n44(wiring, x)
    }
}

fn n46(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(48)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n45(wiring, x)
    }
}

fn n47(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(49)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n46(wiring, x)
    }
}

fn n48(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(50)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n47(wiring, x)
    }
}

fn n49(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(51)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n48(wiring, x)
    }
}

fn n50(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(52)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n49(wiring, x)
    }
}

fn n51(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(53)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n50(wiring, x)
    }
}

fn n52(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(54)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n51(wiring, x)
    }
}

fn n53(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(55)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n52(wiring, x)
    }
}

fn n54(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(56)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n53(wiring, x)
    }
}

fn n55(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(57)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n54(wiring, x)
    }
}

fn n56(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(58)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n55(wiring, x)
    }
}

fn n57(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(59)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n56(wiring, x)
    }
}

fn n58(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(60)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n57(wiring, x)
    }
}

fn n59(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(61)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n58(wiring, x)
    }
}

fn n60(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(62)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n59(wiring, x)
    }
}

fn n61(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(63)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n60(wiring, x)
    }
}

fn n62(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(64)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n61(wiring, x)
    }
}

fn n63(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(65)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n62(wiring, x)
    }
}

fn n64(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(66)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n63(wiring, x)
    }
}

fn n65(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(67)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n64(wiring, x)
    }
}

fn n66(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(68)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n65(wiring, x)
    }
}

fn n67(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(69)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n66(wiring, x)
    }
}

fn n68(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(70)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n67(wiring, x)
    }
}

fn n69(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(71)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n68(wiring, x)
    }
}

fn n70(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(72)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n69(wiring, x)
    }
}

fn n71(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(73)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n70(wiring, x)
    }
}

fn n72(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(74)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n71(wiring, x)
    }
}

fn n73(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(75)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n72(wiring, x)
    }
}

fn n74(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(76)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n73(wiring, x)
    }
}

fn n75(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(77)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n74(wiring, x)
    }
}

fn n76(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(78)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n75(wiring, x)
    }
}

fn n77(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(79)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n76(wiring, x)
    }
}

fn n78(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(80)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n77(wiring, x)
    }
}

fn n79(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(81)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n78(wiring, x)
    }
}

fn n80(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(82)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n79(wiring, x)
    }
}

fn n81(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(83)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n80(wiring, x)
    }
}

fn n82(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(84)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n81(wiring, x)
    }
}

fn n83(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(85)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n82(wiring, x)
    }
}

fn n84(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(86)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n83(wiring, x)
    }
}

fn n85(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(87)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n84(wiring, x)
    }
}

fn n86(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(88)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n85(wiring, x)
    }
}

fn n87(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(89)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n86(wiring, x)
    }
}

fn n88(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(90)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n87(wiring, x)
    }
}

fn n89(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(91)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n88(wiring, x)
    }
}

fn n90(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(92)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n89(wiring, x)
    }
}

fn n91(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(93)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n90(wiring, x)
    }
}

fn n92(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(94)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n91(wiring, x)
    }
}

fn n93(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(95)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n92(wiring, x)
    }
}

fn n94(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(96)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n93(wiring, x)
    }
}

fn n95(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(97)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n94(wiring, x)
    }
}

fn n96(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(98)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n95(wiring, x)
    }
}

fn n97(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(99)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n96(wiring, x)
    }
}

fn n98(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(100)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n97(wiring, x)
    }
}

pub fn n99(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        let Some(_graph) = wiring.enter_graph(at(101)) else {
            return wiring.replay::<i64>(vec![]);
        };
        n98(wiring, x)
    }
}
