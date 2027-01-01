//! Builds the documentation model from the analysed interfaces and their
//! SDOC views. All indices used for lookup stay within this stage.

use std::collections::{BTreeMap, HashMap};

use hgl_analyser::{
    DeclarationKind, Detail, GenericKind, GenericParameter, ModuleFile, Pack, Program, Signature,
};
use hgl_diagnostics::Location;
use hgl_source::{FileId, SourceMap};

use crate::model::{
    Bounds, Declaration, ErrorCode, Generic, Interface, Model, Module, Parameter, Part, ResultType,
    SCHEMA_VERSION, Source,
};
use crate::probe;
use crate::view::{self, ItemDocumentation, SignaturePart, Signatures, WrittenParameter};

/// An analysed declaration's module and declaration indices.
type Id = (usize, usize);

/// Builds the model in module, part and source order (UNIT-1, SDOC-4).
/// SDOC-10 restricts the default model to exported declarations.
pub(crate) fn build<'a>(
    program: &'a Program,
    sources: &SourceMap,
    path: &impl Fn(FileId) -> String,
    private: bool,
    signatures: Signatures,
) -> Model<'a> {
    let mut candidates = BTreeMap::<Id, Vec<Id>>::new();
    for (module, data) in program.modules.iter().enumerate() {
        // UNIT-3, UNIT-14, SDOC-10: only a module's candidates inherit
        // the visibility of their operator.
        if data.application && !private {
            continue;
        }
        for (index, declaration) in data.declarations.iter().enumerate() {
            if declaration.test_owner.is_none()
                && let Some((_, Some(operator))) = declaration.kind.candidate()
            {
                candidates
                    .entry((operator.module, operator.declaration))
                    .or_default()
                    .push((module, index));
            }
        }
    }
    let reader = Reader {
        program,
        sources,
        path,
        signatures,
    };
    Model {
        schema_version: SCHEMA_VERSION,
        modules: program
            .modules
            .iter()
            .enumerate()
            .map(|(module, data)| {
                let mut declarations = Vec::new();
                for (index, declaration) in data.declarations.iter().enumerate() {
                    let module_candidate = declaration.test_owner.is_none()
                        && matches!(declaration.kind.candidate(), Some((_, Some(_))));
                    if module_candidate
                        || declaration
                            .test_owner
                            .is_some_and(|test| data.tests[test].documentation_example)
                        || (!private && !declaration.is_public())
                    {
                        continue;
                    }
                    let id = (module, index);
                    let mut item = reader.declaration(id);
                    if let Some(implementations) = candidates.get(&id) {
                        item.candidates = implementations
                            .iter()
                            .map(|&implementation| reader.declaration(implementation))
                            .collect();
                    }
                    declarations.push(((declaration.file, declaration.at.span.start), item));
                }
                if private {
                    for test in data.tests.iter().filter(|test| !test.documentation_example) {
                        let part = &data.files[test.file];
                        let written = view::test(program, &data.path, test, signatures);
                        declarations.push((
                            (test.file, test.at.span.start),
                            Declaration {
                                kind: "test",
                                name: &test.name,
                                canonical_name: format!("{}::{}", data.path, test.name),
                                role: None,
                                exported: false,
                                signature: written.signature,
                                source: reader.source(&data.path, part, test.at),
                                documentation: written.comment,
                                interface: Interface::default(),
                                members: Vec::new(),
                                candidates: Vec::new(),
                            },
                        ));
                    }
                }
                declarations.sort_by_key(|(position, _)| *position);
                let mut code_comments = HashMap::new();
                let parts = data
                    .files
                    .iter()
                    .map(|part| {
                        let (at, documentation) =
                            view::module_file(program, part, private, &mut code_comments);
                        Part {
                            name: part.part.as_deref(),
                            source: reader.source(&data.path, part, at),
                            documentation,
                        }
                    })
                    .collect();
                // ERR-16, SDOC-10: error codes are not exported, so they
                // appear only when private items are requested.
                let error_codes = if private {
                    data.error_codes
                        .iter()
                        .map(|entry| {
                            let part = &data.files[entry.file];
                            ErrorCode {
                                code: &entry.code,
                                source: reader.source(&data.path, part, entry.at),
                                documentation: code_comments.remove(&entry.at),
                            }
                        })
                        .collect()
                } else {
                    Vec::new()
                };
                Module {
                    name: &data.path,
                    application: data.application,
                    parts,
                    error_codes,
                    declarations: declarations.into_iter().map(|(_, item)| item).collect(),
                }
            })
            .collect(),
    }
}

/// The input used to read interfaces, their source positions and comments.
struct Reader<'a, 'path, F> {
    program: &'a Program,
    sources: &'path SourceMap,
    path: &'path F,
    /// Whether declarations carry their HTML signature projection.
    signatures: Signatures,
}

impl<'a, F: Fn(FileId) -> String> Reader<'a, '_, F> {
    fn source(&self, module: &'a str, part: &'a ModuleFile, at: Location) -> Source<'a> {
        let position = self.sources.file(at.file).line_col(at.span.start);
        Source {
            module,
            part: part.part.as_deref(),
            file: (self.path)(at.file),
            line: position.line,
            column: position.column,
            at,
        }
    }

    fn declaration(&self, (module, index): Id) -> Declaration<'a> {
        let data = &self.program.modules[module];
        let declaration = &data.declarations[index];
        let part = &data.files[declaration.file];
        let detail = data.details.get(index);
        let mut written = view::declaration(self.program, &data.path, declaration, self.signatures);
        // GEN-4: a candidate's canonical name belongs to the operator,
        // whereas its file and text belong to the implementing module.
        let owner = declaration
            .kind
            .candidate()
            .and_then(|(_, operator)| operator)
            .map_or(data, |operator| &self.program.modules[operator.module]);
        let canonical_name = match declaration.test_owner {
            Some(test) => format!(
                "{}::{}::{}",
                data.path, data.tests[test].name, declaration.name
            ),
            None => format!("{}::{}", owner.path, declaration.name),
        };
        let mut interface = Interface {
            requires: written.requires,
            expects: written.expects,
            properties: written.properties,
            abstract_struct: written.abstract_struct,
            ..Interface::default()
        };
        let mut members = Vec::new();
        let container = MemberContainer {
            reader: self,
            module: &data.path,
            part,
            canonical_name: &canonical_name,
            exported: declaration.is_public(),
        };
        match detail {
            Some(Detail::Callable(signature)) => callable(
                signature,
                written.parameters,
                written.result,
                &mut interface,
            ),
            Some(Detail::Struct(shape)) => {
                interface.generic_parameters = generics(&shape.generics, &mut written.parameters);
                interface.parents = shape.parents.iter().map(ToString::to_string).collect();
                for field in &shape.fields {
                    let ty = field.ty.as_ref().or_else(|| {
                        // A field that only overrides a parent's default
                        // still has its analysed member type (TYPE-4).
                        shape
                            .members
                            .iter()
                            .find(|member| member.name == field.name)
                            .map(|member| &member.ty)
                    });
                    members.push(container.member(
                        "field",
                        written.members.remove(&field.at),
                        &field.name,
                        field.at,
                        ty.map(ToString::to_string),
                        None,
                    ));
                }
            }
            Some(Detail::Enum(shape)) => {
                for member in &shape.members {
                    members.push(container.member(
                        "enumMember",
                        written.members.remove(&member.at),
                        &member.name,
                        member.at,
                        None,
                        member.value.map(|value| value.to_string()),
                    ));
                }
            }
            Some(Detail::Native(shape)) => {
                for property in &shape.properties {
                    members.push(container.member(
                        "nativeProperty",
                        written.members.remove(&property.at),
                        &property.name,
                        property.at,
                        Some(property.ty.to_string()),
                        None,
                    ));
                }
            }
            Some(Detail::Constant(ty)) => {
                interface.ty = Some(ty.to_string());
                interface.value = written.item.initializer;
            }
            Some(Detail::Plain) | None => {}
        }
        Declaration {
            kind: kind(declaration.kind),
            name: &declaration.name,
            canonical_name,
            role: declaration.kind.role().map(|role| role.as_str()),
            exported: declaration.is_public(),
            signature: written.item.signature,
            source: self.source(&data.path, part, declaration.at),
            documentation: written.item.comment,
            interface,
            members,
            candidates: Vec::new(),
        }
    }
}

/// Where a struct field, enum member or native property is documented.
struct MemberContainer<'a, 'b, 'path, F> {
    reader: &'b Reader<'a, 'path, F>,
    module: &'a str,
    part: &'a ModuleFile,
    canonical_name: &'b str,
    exported: bool,
}

impl<'a, F: Fn(FileId) -> String> MemberContainer<'a, '_, '_, F> {
    fn member(
        &self,
        kind: &'static str,
        written: Option<ItemDocumentation>,
        name: &'a str,
        at: Location,
        ty: Option<String>,
        value: Option<String>,
    ) -> Declaration<'a> {
        let written = written.unwrap_or_else(|| ItemDocumentation {
            signature: match self.reader.signatures {
                Signatures::Skip => Vec::new(),
                Signatures::Project => {
                    probe::projected();
                    vec![SignaturePart::Text(name.to_owned())]
                }
            },
            comment: None,
            initializer: None,
        });
        Declaration {
            kind,
            name,
            canonical_name: format!("{}.{name}", self.canonical_name),
            role: None,
            exported: self.exported,
            signature: written.signature,
            source: self.reader.source(self.module, self.part, at),
            documentation: written.comment,
            interface: Interface {
                ty,
                default: written.initializer,
                value,
                ..Interface::default()
            },
            members: Vec::new(),
            candidates: Vec::new(),
        }
    }
}

fn kind(declaration: DeclarationKind) -> &'static str {
    match declaration {
        DeclarationKind::Function(_) => "function",
        DeclarationKind::NativeFunction(_) => "nativeFunction",
        DeclarationKind::NativeImplementation(_) => "nativeImplementation",
        DeclarationKind::Operator => "operator",
        DeclarationKind::Dispatch => "dispatch",
        DeclarationKind::Mesh => "mesh",
        DeclarationKind::Implementation(..) => "candidate",
        DeclarationKind::NativeCandidate(..) => "nativeCandidate",
        DeclarationKind::NativeCandidateImplementation(_) => "nativeCandidateImplementation",
        DeclarationKind::Struct => "struct",
        DeclarationKind::Enum => "enum",
        DeclarationKind::NativeType => "nativeType",
        DeclarationKind::Constant => "constant",
        DeclarationKind::Interface(kind) => kind.as_str(),
        DeclarationKind::Adaptor => "adaptor",
        DeclarationKind::NativeAdaptor => "nativeAdaptor",
        DeclarationKind::NativeAdaptorImplementation => "nativeAdaptorImplementation",
    }
}

fn callable<'a>(
    signature: &'a Signature,
    mut written: HashMap<Location, WrittenParameter>,
    result: Option<String>,
    interface: &mut Interface<'a>,
) {
    interface.generic_parameters = generics(&signature.generics, &mut written);
    for (configuration, output) in [
        (true, &mut interface.configuration_parameters),
        (false, &mut interface.parameters),
    ] {
        for parameter in signature.parameters.iter().filter(|parameter| {
            // SVC-3: no interface writes its option `path`.
            parameter.configuration == configuration && !parameter.unwritten()
        }) {
            let (written, default) = written_parameter(written.remove(&parameter.at));
            output.push(Parameter {
                name: &parameter.name,
                ty: parameter.ty.to_string(),
                written,
                constant: parameter.constant,
                var: parameter.var,
                reference: parameter.reference,
                pack: parameter.pack.map(|pack| match pack {
                    Pack::Named => "named",
                    Pack::Positional => "positional",
                }),
                bounds: parameter.pack.map(|_| Bounds {
                    minimum: parameter.pack_bounds.0,
                    maximum: parameter.pack_bounds.1,
                }),
                default,
            });
        }
    }
    interface.result = signature.result.as_ref().map(|ty| ResultType {
        ty: ty.to_string(),
        written: result,
        reference: signature.reference,
    });
}

fn generics<'a>(
    parameters: &'a [GenericParameter],
    written: &mut HashMap<Location, WrittenParameter>,
) -> Vec<Generic<'a>> {
    parameters
        .iter()
        .map(|parameter| {
            let (written, default) = written_parameter(written.remove(&parameter.at));
            let (kind, ty, bounds) = match &parameter.kind {
                GenericKind::Plain => ("plain", None, None),
                GenericKind::Type => ("type", None, None),
                GenericKind::Pack { minimum, maximum } => (
                    "pack",
                    None,
                    Some(Bounds {
                        minimum: *minimum,
                        maximum: *maximum,
                    }),
                ),
                GenericKind::Value(ty) => ("value", Some(ty.to_string()), None),
            };
            Generic {
                name: &parameter.name,
                kind,
                ty,
                bounds,
                written,
                default,
            }
        })
        .collect()
}

fn written_parameter(parameter: Option<WrittenParameter>) -> (Option<String>, Option<String>) {
    parameter.map_or((None, None), |parameter| {
        (Some(parameter.text), parameter.default)
    })
}
