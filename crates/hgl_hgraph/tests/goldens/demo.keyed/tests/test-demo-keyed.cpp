// Written by the hgl compiler for hgraph's C++ API. Do not edit.
#include <hglrt/host.h>

namespace hgl::demo_hgl::keyed_hgl::m_::t_
{
void a_set_ticks_only_where_it_changes_hgl();
void two_writes_of_a_set_are_one_change_hgl();
void a_lifted_call_reads_the_set_whole_hgl();
void a_set_relayed_whole_publishes_its_change_hgl();
void a_set_of_texts_hgl();
void a_dictionary_ticks_only_where_it_changes_hgl();
void ignored_removals_establish_only_missing_dictionary_validity_hgl();
void a_lifted_call_reads_the_dictionary_whole_hgl();
void a_dictionary_relayed_whole_publishes_each_entry_hgl();
void a_dictionary_of_sets_hgl();
void an_entry_of_a_dictionary_is_read_checked_hgl();
}  // namespace hgl::demo_hgl::keyed_hgl::m_::t_

namespace
{
// Each test, by its identity, `module.path::name` (TST-15).
const ::hglrt::testing::Registration test_0_{"demo.keyed::a_set_ticks_only_where_it_changes", &::hgl::demo_hgl::keyed_hgl::m_::t_::a_set_ticks_only_where_it_changes_hgl};
const ::hglrt::testing::Registration test_1_{"demo.keyed::two_writes_of_a_set_are_one_change", &::hgl::demo_hgl::keyed_hgl::m_::t_::two_writes_of_a_set_are_one_change_hgl};
const ::hglrt::testing::Registration test_2_{"demo.keyed::a_lifted_call_reads_the_set_whole", &::hgl::demo_hgl::keyed_hgl::m_::t_::a_lifted_call_reads_the_set_whole_hgl};
const ::hglrt::testing::Registration test_3_{"demo.keyed::a_set_relayed_whole_publishes_its_change", &::hgl::demo_hgl::keyed_hgl::m_::t_::a_set_relayed_whole_publishes_its_change_hgl};
const ::hglrt::testing::Registration test_4_{"demo.keyed::a_set_of_texts", &::hgl::demo_hgl::keyed_hgl::m_::t_::a_set_of_texts_hgl};
const ::hglrt::testing::Registration test_5_{"demo.keyed::a_dictionary_ticks_only_where_it_changes", &::hgl::demo_hgl::keyed_hgl::m_::t_::a_dictionary_ticks_only_where_it_changes_hgl};
const ::hglrt::testing::Registration test_6_{"demo.keyed::ignored_removals_establish_only_missing_dictionary_validity", &::hgl::demo_hgl::keyed_hgl::m_::t_::ignored_removals_establish_only_missing_dictionary_validity_hgl};
const ::hglrt::testing::Registration test_7_{"demo.keyed::a_lifted_call_reads_the_dictionary_whole", &::hgl::demo_hgl::keyed_hgl::m_::t_::a_lifted_call_reads_the_dictionary_whole_hgl};
const ::hglrt::testing::Registration test_8_{"demo.keyed::a_dictionary_relayed_whole_publishes_each_entry", &::hgl::demo_hgl::keyed_hgl::m_::t_::a_dictionary_relayed_whole_publishes_each_entry_hgl};
const ::hglrt::testing::Registration test_9_{"demo.keyed::a_dictionary_of_sets", &::hgl::demo_hgl::keyed_hgl::m_::t_::a_dictionary_of_sets_hgl};
const ::hglrt::testing::Registration test_10_{"demo.keyed::an_entry_of_a_dictionary_is_read_checked", &::hgl::demo_hgl::keyed_hgl::m_::t_::an_entry_of_a_dictionary_is_read_checked_hgl};
}  // namespace

int main(int argc, char **argv)
{
    return ::hglrt::testing::main(argc, argv);
}
