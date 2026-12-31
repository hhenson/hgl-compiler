//! The fixture folders that the SDK harness runs, each as one program. The
//! file order tests of `hgl_hgraph` (`tests/emit/file_order.rs`) read the
//! same list, so a new folder gets its line here and nowhere else.

/// Calls the macro named by `$row` with each folder's test name and path.
/// The name is the folder's, with `_` for `/`: the packed runner finds the
/// suite of a changed fixture by it.
macro_rules! sdk_folders {
    ($row:ident) => {
        $row!(calls, "calls");
        $row!(collections, "collections");
        $row!(elements, "elements");
        $row!(integration, "integration");
        // EXPR-33: these make_set_ and make_dict_ candidates apply program-wide.
        $row!(literals, "literals");
        $row!(operators, "operators");
        $row!(temporal, "temporal");
        $row!(values, "values");
        $row!(windows, "windows");

        $row!(full_atomic, "full/atomic");

        // EXPR-14: a candidate with an ordinary abs parameter would change
        // the diagnostic for eq_ in the generics suite.
        $row!(full_candidates, "full/candidates");
        $row!(full_collections, "full/collections");
        $row!(full_constraints, "full/constraints");
        $row!(full_generics, "full/generics");
        $row!(full_graph, "full/graph");
        $row!(full_keyed, "full/keyed");
        $row!(full_modules, "full/modules");
        $row!(full_operators, "full/operators");
        $row!(full_packs, "full/packs");
        $row!(full_timing, "full/timing");

        $row!(branches, "branches");
        $row!(calls_and_types, "calls_and_types");
        $row!(captures, "captures");
        $row!(map_children, "map_children");
        $row!(outputs, "outputs");
        $row!(selection, "selection");
        $row!(services, "services");
        $row!(struct_connections, "struct_connections");
        $row!(validity, "validity");

        $row!(full_branches, "full/branches");
        $row!(full_formatting, "full/formatting");
        $row!(full_nullable, "full/nullable");
        $row!(full_places, "full/places");
        $row!(full_services, "full/services");
        $row!(full_types, "full/types");
        $row!(full_validity, "full/validity");
        $row!(full_wakes, "full/wakes");
    };
}
