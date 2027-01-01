pub mod m {

    use hgl_engine::{Place, Wire, Wiring};

    const FILE: &str = "printed_once.hgl";

    const fn at(line: u32) -> Place {
        Place { file: FILE, line }
    }

    fn wired(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
        x
    }

    fn noted(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
        {
            #[allow(unused_braces, unused_parens)]
            let made = (|| -> ::std::result::Result<(), ::hgl_engine::Fault> {
                let _ = {
                    let temp3: ::hgl_engine::types::Str = ::hgl_engine::types::Str::from("noted");
                    crate::core_::debug_print___pack___pack___arguments_const(temp3)?
                };
                Ok(())
            })();
            if let Err(fault) = made {
                wiring.fail(fault);
                return wiring.replay::<i64>(vec![]);
            }
        }
        x
    }

    pub fn copied(wiring: &mut Wiring, ended: Wire<bool>, x: Wire<i64>) -> Wire<i64> {
        let mut last = x;
        wiring.switch_in_order(const { &::hgl_engine::NodeDesc { name: "if", at: crate::m::at(15) } }, ended, |cases| {
        cases.case(true, |wiring| {
            let ended = wiring.outer(ended);
            let x = wiring.outer(x);
            let mut last = wiring.held(last);
            last = { let Some(_graph) = wiring.enter_graph(crate::m::at(16)) else { return wiring.replay::<i64>(vec![]); }; crate::m::wired(wiring, x) };
            if wiring.failure().is_some() {
                return wiring.replay::<i64>(vec![]);
            }
            wiring.if_else(const { &::hgl_engine::NodeDesc { name: "if", at: crate::m::at(17) } }, ended, |wiring| {
                let x = wiring.outer(x);
                let mut last = wiring.held(last);
                x
            }, |wiring| {
                let x = wiring.outer(x);
                let mut last = wiring.held(last);
                {
                    if !wiring.continues(2) { return wiring.replay::<i64>(vec![]); }
                    {
                        #[allow(unused_braces, unused_parens)]
                        let made = (|| -> ::std::result::Result<(), ::hgl_engine::Fault> {
                            let _ = { let temp3: ::hgl_engine::types::Str = ::hgl_engine::types::Str::from("tail"); crate::core_::debug_print___pack___pack___arguments_const_2(temp3)? };
                            Ok(())
                        })();
                        if let Err(fault) = made { wiring.fail(fault); return wiring.replay::<i64>(vec![]); }
                    }
                    wiring.reads(last);
                    let twice = { let Some(_graph) = wiring.enter_graph(crate::m::at(23)) else { return wiring.replay::<i64>(vec![]); }; crate::m::noted(wiring, last) };
                    if wiring.failure().is_some() {
                        return wiring.replay::<i64>(vec![]);
                    }
                    twice
                }
            })
        });
        cases.case(false, |wiring| {
            let ended = wiring.outer(ended);
            let x = wiring.outer(x);
            let mut last = wiring.held(last);
            wiring.reads(last);
            last = { let Some(_graph) = wiring.enter_graph(crate::m::at(19)) else { return wiring.replay::<i64>(vec![]); }; crate::m::wired(wiring, last) };
            if wiring.failure().is_some() {
                return wiring.replay::<i64>(vec![]);
            }
            {
                #[allow(unused_braces, unused_parens)]
                let made = (|| -> ::std::result::Result<(), ::hgl_engine::Fault> {
                    let _ = { let temp3: ::hgl_engine::types::Str = ::hgl_engine::types::Str::from("other"); crate::core_::debug_print___pack___pack___arguments_const_1(temp3)? };
                    Ok(())
                })();
                if let Err(fault) = made { wiring.fail(fault); return wiring.replay::<i64>(vec![]); }
            }
            {
                if !wiring.continues(1) { return wiring.replay::<i64>(vec![]); }
                {
                    #[allow(unused_braces, unused_parens)]
                    let made = (|| -> ::std::result::Result<(), ::hgl_engine::Fault> {
                        let _ = { let temp3: ::hgl_engine::types::Str = ::hgl_engine::types::Str::from("tail"); crate::core_::debug_print___pack___pack___arguments_const_2(temp3)? };
                        Ok(())
                    })();
                    if let Err(fault) = made { wiring.fail(fault); return wiring.replay::<i64>(vec![]); }
                }
                wiring.reads(last);
                let twice = { let Some(_graph) = wiring.enter_graph(crate::m::at(23)) else { return wiring.replay::<i64>(vec![]); }; crate::m::noted(wiring, last) };
                if wiring.failure().is_some() {
                    return wiring.replay::<i64>(vec![]);
                }
                twice
            }
        });
    })
    }
}
pub mod core_ {

    #[allow(unused_parens, unused_braces)]
    pub fn debug_print___pack___pack___arguments_const(
        mut fmt_str: ::hgl_engine::types::Str,
    ) -> ::std::result::Result<(), ::hgl_engine::Fault> {
        let _ = {
            let temp3: ::hgl_engine::types::Str = {
                ::hgl_engine::types::Str::from(
                    (|lhs: ::hgl_engine::types::Str, rhs: ::hgl_engine::types::Str| {
                        hgl_value_rules::text::concat(&lhs, &rhs)
                    })(
                        {
                            let mut temp2 = ::std::string::String::new();
                            temp2.push_str("noted");
                            ::hgl_engine::types::Str::from(temp2)
                        },
                        ::hgl_engine::types::Str::from("\n"),
                    ),
                )
            };
            let temp5: bool = true;
            let temp4: ::hgl_engine::types::Member =
                ::hgl_engine::types::Member::new(0, "Stream.out");
            ::hgl_value_rules::output::write(
                &temp3,
                if temp4.index() == 0 {
                    ::hgl_value_rules::output::Stream::Out
                } else {
                    ::hgl_value_rules::output::Stream::Err
                },
                temp5,
            )
        };
        Ok(())
    }

    #[allow(unused_parens, unused_braces)]
    pub fn debug_print___pack___pack___arguments_const_1(
        mut fmt_str: ::hgl_engine::types::Str,
    ) -> ::std::result::Result<(), ::hgl_engine::Fault> {
        let _ = {
            let temp3: ::hgl_engine::types::Str = {
                ::hgl_engine::types::Str::from(
                    (|lhs: ::hgl_engine::types::Str, rhs: ::hgl_engine::types::Str| {
                        hgl_value_rules::text::concat(&lhs, &rhs)
                    })(
                        {
                            let mut temp2 = ::std::string::String::new();
                            temp2.push_str("other");
                            ::hgl_engine::types::Str::from(temp2)
                        },
                        ::hgl_engine::types::Str::from("\n"),
                    ),
                )
            };
            let temp5: bool = true;
            let temp4: ::hgl_engine::types::Member =
                ::hgl_engine::types::Member::new(0, "Stream.out");
            ::hgl_value_rules::output::write(
                &temp3,
                if temp4.index() == 0 {
                    ::hgl_value_rules::output::Stream::Out
                } else {
                    ::hgl_value_rules::output::Stream::Err
                },
                temp5,
            )
        };
        Ok(())
    }

    #[allow(unused_parens, unused_braces)]
    pub fn debug_print___pack___pack___arguments_const_2(
        mut fmt_str: ::hgl_engine::types::Str,
    ) -> ::std::result::Result<(), ::hgl_engine::Fault> {
        let _ = {
            let temp3: ::hgl_engine::types::Str = {
                ::hgl_engine::types::Str::from(
                    (|lhs: ::hgl_engine::types::Str, rhs: ::hgl_engine::types::Str| {
                        hgl_value_rules::text::concat(&lhs, &rhs)
                    })(
                        {
                            let mut temp2 = ::std::string::String::new();
                            temp2.push_str("tail");
                            ::hgl_engine::types::Str::from(temp2)
                        },
                        ::hgl_engine::types::Str::from("\n"),
                    ),
                )
            };
            let temp5: bool = true;
            let temp4: ::hgl_engine::types::Member =
                ::hgl_engine::types::Member::new(0, "Stream.out");
            ::hgl_value_rules::output::write(
                &temp3,
                if temp4.index() == 0 {
                    ::hgl_value_rules::output::Stream::Out
                } else {
                    ::hgl_value_rules::output::Stream::Err
                },
                temp5,
            )
        };
        Ok(())
    }
}
