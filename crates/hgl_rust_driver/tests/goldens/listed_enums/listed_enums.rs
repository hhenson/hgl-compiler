pub mod left {

    use hgl_engine::{Cx, Fault, In, NodeDesc, Out, Piece, Place, Wire, Wiring, stored};

    const FILE: &str = "left.hgl";

    const fn at(line: u32) -> Place {
        Place { file: FILE, line }
    }

    pub fn left_text(
        wiring: &mut Wiring,
        span: Wire<::hgl_value_rules::temporal::Duration>,
    ) -> Wire<::hgl_engine::types::Str> {
        stored! { struct Value0 {} }
        stored! { struct Settings0 { p0: ::hgl_engine::types::Str, p1: ::hgl_engine::types::Str, p2: ::hgl_engine::types::Str, p4: ::std::vec::Vec<::hgl_engine::types::Member>,  } }
        impl Piece for Value0 {
            const DESC: &'static NodeDesc = &NodeDesc {
                name: "format",
                at: crate::left::at(5),
            };

            type Consts = Settings0;
            type In = (::hgl_value_rules::temporal::Duration,);
            type Out = ::hgl_engine::types::Str;
            fn init(_: &Self::Consts) -> Result<Self, Fault> {
                Ok(Self {})
            }
            #[allow(unused_parens, unused_braces)]
            fn run(
                &mut self,
                settings: &Self::Consts,
                (p3,): (In<'_, ::hgl_value_rules::temporal::Duration>,),
                out: &mut Out<'_, Self::Out>,
                _: &mut Cx<'_>,
            ) -> Result<(), Fault> {
                if let Some(p3) = p3.value().cloned() {
                    out.write({
                        let argument0 = settings.p2.clone();
                        let argument1 = p3;
                        let argument2 = settings.p4.clone();
                        let argument3 = settings.p0.clone();
                        let argument4 = settings.p1.clone();
                        {
                            let temp3: ::hgl_value_rules::temporal::Duration = argument1;
                            let temp4: ::std::vec::Vec<::hgl_engine::types::Member> =
                                argument2.clone();
                            let temp5: ::hgl_engine::types::Str = argument3.clone();
                            let temp6: ::hgl_engine::types::Str = argument4.clone();
                            let mut temp2 = ::std::string::String::new();
                            ::hgl_value_rules::pattern::format_duration(
                                &mut temp2,
                                temp3,
                                &::hgl_value_rules::format::Spec::DEFAULT,
                                &[],
                            );
                            temp2.push_str(" ");
                            if temp4.is_empty() {
                                temp2.push_str("[]");
                            } else {
                                temp2.push_str("[");
                                for (temp4, temp5) in temp4.iter().enumerate() {
                                    if temp4 > 0 {
                                        temp2.push_str(", ");
                                    }
                                    temp2.push_str(["buy", "sell"][temp5.index() as usize]);
                                }
                                temp2.push_str("]");
                            }
                            ::hgl_engine::types::Str::from(temp2)
                        }
                    });
                }
                Ok(())
            }
        }
        let labels: ::std::vec::Vec<::hgl_engine::types::Member> = {
            #[allow(unused_braces, unused_parens)] let made = (|| -> ::std::result::Result<::std::vec::Vec<::hgl_engine::types::Member>, ::hgl_engine::Fault> { Ok(::std::vec::Vec::<::hgl_engine::types::Member>::from([::hgl_engine::types::Member::new(0, "Side.buy")])) })();
            match made {
                Ok(value) => value,
                Err(fault) => {
                    wiring.fail(fault);
                    return wiring.replay::<::hgl_engine::types::Str>(vec![]);
                }
            }
        };
        {
            let settings_value = Settings0 {
                p0: ::hgl_engine::types::Str::from("<not valid>"),
                p1: ::hgl_engine::types::Str::from("*"),
                p2: ::hgl_engine::types::Str::from("{} {}"),
                p4: labels.clone(),
            };
            let settings_key = (
                settings_value.p0.clone(),
                settings_value.p1.clone(),
                settings_value.p2.clone(),
                settings_value
                    .p4
                    .iter()
                    .copied()
                    .map(::hgl_engine::Wiring::setting_bits)
                    .collect::<::std::vec::Vec<u64>>(),
            );
            wiring.value_call::<Value0, _, _>(
                "format:\"{} {}\":3,4:cccwc:str,str,str,list<left::Side>",
                settings_value,
                (span,),
                [span.node()],
                settings_key,
            )
        }
    }
}
pub mod m {

    use hgl_engine::{Cx, Fault, In, NodeDesc, Out, Piece, Place, Wire, Wiring, stored};

    const FILE: &str = "m.hgl";

    const fn at(line: u32) -> Place {
        Place { file: FILE, line }
    }

    pub fn both(
        wiring: &mut Wiring,
        span: Wire<::hgl_value_rules::temporal::Duration>,
    ) -> Wire<::hgl_engine::types::Str> {
        stored! {
            struct Add0 {}
        }
        impl Piece for Add0 {
            const DESC: &'static NodeDesc = &NodeDesc {
                name: "add_",
                at: crate::m::at(10),
            };
            type Consts = ();
            type In = (::hgl_engine::types::Str, ::hgl_engine::types::Str);
            type Out = ::hgl_engine::types::Str;

            fn init((): &()) -> Result<Self, Fault> {
                Ok(Self {})
            }

            fn run(
                &mut self,
                (): &(),
                (lhs, rhs): (
                    In<'_, ::hgl_engine::types::Str>,
                    In<'_, ::hgl_engine::types::Str>,
                ),
                out: &mut Out<'_, ::hgl_engine::types::Str>,
                _: &mut Cx<'_>,
            ) -> Result<(), Fault> {
                if let Some(lhs) = lhs.value().cloned()
                    && let Some(rhs) = rhs.value().cloned()
                {
                    let result = hgl_value_rules::text::concat(&lhs, &rhs);
                    let result = ::hgl_engine::types::Str::from(result);
                    out.write(result);
                }
                Ok(())
            }
        }

        let first = {
            let Some(_graph) = wiring.enter_graph(crate::m::at(8)) else {
                return wiring.replay::<::hgl_engine::types::Str>(vec![]);
            };
            crate::left::left_text(wiring, span)
        };
        if wiring.failure().is_some() {
            return wiring.replay::<::hgl_engine::types::Str>(vec![]);
        }
        let second = {
            let Some(_graph) = wiring.enter_graph(crate::m::at(9)) else {
                return wiring.replay::<::hgl_engine::types::Str>(vec![]);
            };
            crate::right::right_text(wiring, span)
        };
        if wiring.failure().is_some() {
            return wiring.replay::<::hgl_engine::types::Str>(vec![]);
        }
        wiring.lifted::<Add0>((84, ""), (), (first, second))
    }
}
pub mod right {

    use hgl_engine::{Cx, Fault, In, NodeDesc, Out, Piece, Place, Wire, Wiring, stored};

    const FILE: &str = "right.hgl";

    const fn at(line: u32) -> Place {
        Place { file: FILE, line }
    }

    pub fn right_text(
        wiring: &mut Wiring,
        span: Wire<::hgl_value_rules::temporal::Duration>,
    ) -> Wire<::hgl_engine::types::Str> {
        stored! { struct Value0 {} }
        stored! { struct Settings0 { p0: ::hgl_engine::types::Str, p1: ::hgl_engine::types::Str, p2: ::hgl_engine::types::Str, p4: ::std::vec::Vec<::hgl_engine::types::Member>,  } }
        impl Piece for Value0 {
            const DESC: &'static NodeDesc = &NodeDesc {
                name: "format",
                at: crate::right::at(5),
            };

            type Consts = Settings0;
            type In = (::hgl_value_rules::temporal::Duration,);
            type Out = ::hgl_engine::types::Str;
            fn init(_: &Self::Consts) -> Result<Self, Fault> {
                Ok(Self {})
            }
            #[allow(unused_parens, unused_braces)]
            fn run(
                &mut self,
                settings: &Self::Consts,
                (p3,): (In<'_, ::hgl_value_rules::temporal::Duration>,),
                out: &mut Out<'_, Self::Out>,
                _: &mut Cx<'_>,
            ) -> Result<(), Fault> {
                if let Some(p3) = p3.value().cloned() {
                    out.write({
                        let argument0 = settings.p2.clone();
                        let argument1 = p3;
                        let argument2 = settings.p4.clone();
                        let argument3 = settings.p0.clone();
                        let argument4 = settings.p1.clone();
                        {
                            let temp3: ::hgl_value_rules::temporal::Duration = argument1;
                            let temp4: ::std::vec::Vec<::hgl_engine::types::Member> =
                                argument2.clone();
                            let temp5: ::hgl_engine::types::Str = argument3.clone();
                            let temp6: ::hgl_engine::types::Str = argument4.clone();
                            let mut temp2 = ::std::string::String::new();
                            ::hgl_value_rules::pattern::format_duration(
                                &mut temp2,
                                temp3,
                                &::hgl_value_rules::format::Spec::DEFAULT,
                                &[],
                            );
                            temp2.push_str(" ");
                            if temp4.is_empty() {
                                temp2.push_str("[]");
                            } else {
                                temp2.push_str("[");
                                for (temp4, temp5) in temp4.iter().enumerate() {
                                    if temp4 > 0 {
                                        temp2.push_str(", ");
                                    }
                                    temp2.push_str(["sell", "buy"][temp5.index() as usize]);
                                }
                                temp2.push_str("]");
                            }
                            ::hgl_engine::types::Str::from(temp2)
                        }
                    });
                }
                Ok(())
            }
        }
        let labels: ::std::vec::Vec<::hgl_engine::types::Member> = {
            #[allow(unused_braces, unused_parens)] let made = (|| -> ::std::result::Result<::std::vec::Vec<::hgl_engine::types::Member>, ::hgl_engine::Fault> { Ok(::std::vec::Vec::<::hgl_engine::types::Member>::from([::hgl_engine::types::Member::new(0, "Side.sell")])) })();
            match made {
                Ok(value) => value,
                Err(fault) => {
                    wiring.fail(fault);
                    return wiring.replay::<::hgl_engine::types::Str>(vec![]);
                }
            }
        };
        {
            let settings_value = Settings0 {
                p0: ::hgl_engine::types::Str::from("<not valid>"),
                p1: ::hgl_engine::types::Str::from("*"),
                p2: ::hgl_engine::types::Str::from("{} {}"),
                p4: labels.clone(),
            };
            let settings_key = (
                settings_value.p0.clone(),
                settings_value.p1.clone(),
                settings_value.p2.clone(),
                settings_value
                    .p4
                    .iter()
                    .copied()
                    .map(::hgl_engine::Wiring::setting_bits)
                    .collect::<::std::vec::Vec<u64>>(),
            );
            wiring.value_call::<Value0, _, _>(
                "format:\"{} {}\":3,4:cccwc:str,str,str,list<right::Side>",
                settings_value,
                (span,),
                [span.node()],
                settings_key,
            )
        }
    }
}
