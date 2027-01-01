use hgl_engine::{Place, Wire, Wiring};

const FILE: &str = "m.hgl";

const fn at(line: u32) -> Place {
    Place { file: FILE, line }
}

#[allow(unused_parens, unused_braces)]
pub fn said(mut text: ::hgl_engine::types::Str) -> ::std::result::Result<(), ::hgl_engine::Fault> {
    let _ = {
        let temp3: ::hgl_engine::types::Str = text.clone();
        let temp4: ::hgl_engine::types::Member = ::hgl_engine::types::Member::new(0, "Stream.out");
        let temp5: bool = false;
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

fn wired(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    x
}

fn noted(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {
    {
        #[allow(unused_braces, unused_parens)]
        let made = (|| -> ::std::result::Result<(), ::hgl_engine::Fault> {
            let _ = {
                let temp3: ::hgl_engine::types::Str = ::hgl_engine::types::Str::from("noted\n");
                crate::said(temp3)?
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
    wiring.switch_in_order(
        const {
            &::hgl_engine::NodeDesc {
                name: "if",
                at: crate::at(17),
            }
        },
        ended,
        |cases| {
            cases.case(true, |wiring| {
                let ended = wiring.outer(ended);
                let x = wiring.outer(x);
                let mut last = wiring.held(last);
                last = {
                    let Some(_graph) = wiring.enter_graph(crate::at(18)) else {
                        return wiring.replay::<i64>(vec![]);
                    };
                    crate::wired(wiring, x)
                };
                if wiring.failure().is_some() {
                    return wiring.replay::<i64>(vec![]);
                }
                wiring.if_else(
                    const {
                        &::hgl_engine::NodeDesc {
                            name: "if",
                            at: crate::at(19),
                        }
                    },
                    ended,
                    |wiring| {
                        let x = wiring.outer(x);
                        let mut last = wiring.held(last);
                        x
                    },
                    |wiring| {
                        let x = wiring.outer(x);
                        let mut last = wiring.held(last);
                        {
                            if !wiring.continues(2) {
                                return wiring.replay::<i64>(vec![]);
                            }
                            {
                                #[allow(unused_braces, unused_parens)]
                                let made =
                                    (|| -> ::std::result::Result<(), ::hgl_engine::Fault> {
                                        let _ = {
                                            let temp3: ::hgl_engine::types::Str =
                                                ::hgl_engine::types::Str::from("tail\n");
                                            crate::said(temp3)?
                                        };
                                        Ok(())
                                    })();
                                if let Err(fault) = made {
                                    wiring.fail(fault);
                                    return wiring.replay::<i64>(vec![]);
                                }
                            }
                            wiring.reads(last);
                            let twice = {
                                let Some(_graph) = wiring.enter_graph(crate::at(25)) else {
                                    return wiring.replay::<i64>(vec![]);
                                };
                                crate::noted(wiring, last)
                            };
                            if wiring.failure().is_some() {
                                return wiring.replay::<i64>(vec![]);
                            }
                            return twice;
                        }
                    },
                )
            });
            cases.case(false, |wiring| {
                let ended = wiring.outer(ended);
                let x = wiring.outer(x);
                let mut last = wiring.held(last);
                wiring.reads(last);
                last = {
                    let Some(_graph) = wiring.enter_graph(crate::at(21)) else {
                        return wiring.replay::<i64>(vec![]);
                    };
                    crate::wired(wiring, last)
                };
                if wiring.failure().is_some() {
                    return wiring.replay::<i64>(vec![]);
                }
                {
                    #[allow(unused_braces, unused_parens)]
                    let made = (|| -> ::std::result::Result<(), ::hgl_engine::Fault> {
                        let _ = {
                            let temp3: ::hgl_engine::types::Str =
                                ::hgl_engine::types::Str::from("other\n");
                            crate::said(temp3)?
                        };
                        Ok(())
                    })();
                    if let Err(fault) = made {
                        wiring.fail(fault);
                        return wiring.replay::<i64>(vec![]);
                    }
                }
                {
                    if !wiring.continues(1) {
                        return wiring.replay::<i64>(vec![]);
                    }
                    {
                        #[allow(unused_braces, unused_parens)]
                        let made = (|| -> ::std::result::Result<(), ::hgl_engine::Fault> {
                            let _ = {
                                let temp3: ::hgl_engine::types::Str =
                                    ::hgl_engine::types::Str::from("tail\n");
                                crate::said(temp3)?
                            };
                            Ok(())
                        })();
                        if let Err(fault) = made {
                            wiring.fail(fault);
                            return wiring.replay::<i64>(vec![]);
                        }
                    }
                    wiring.reads(last);
                    let twice = {
                        let Some(_graph) = wiring.enter_graph(crate::at(25)) else {
                            return wiring.replay::<i64>(vec![]);
                        };
                        crate::noted(wiring, last)
                    };
                    if wiring.failure().is_some() {
                        return wiring.replay::<i64>(vec![]);
                    }
                    return twice;
                }
            });
        },
    )
}
