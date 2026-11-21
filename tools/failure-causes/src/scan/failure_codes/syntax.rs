use std::collections::BTreeSet;

use quote::ToTokens;
use serde::Serialize;
use syn::visit::{self, Visit};
use syn::{Attribute, Expr, FnArg, Item, Member, Pat};

use super::super::{Body, Helpers, Source, expr_path, function_bodies, preview, production};
use super::profile::{ProductSelection, package_name};
use super::symbols::{Bindings, Definitions, Resolver, Scope, Value, Values, unknown};

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Category {
    Adapter,
    Operation,
    Host,
    WorkerStartup,
    Generation,
}

impl Category {
    fn owner(owner: &str) -> Option<Self> {
        match owner {
            "AdapterFailure" => Some(Self::Adapter),
            "OperationFailureV1" => Some(Self::Operation),
            "SelectedHostError" => Some(Self::Host),
            "NativeWorkerError" | "NativeWorkerProcessError" => Some(Self::WorkerStartup),
            "GenerationError" => Some(Self::Generation),
            _ => None,
        }
    }
}

#[derive(Clone)]
pub(super) struct Site {
    pub(crate) crate_name: String,
    pub(crate) file: String,
    pub(crate) symbol: String,
    pub(crate) category: Category,
    pub(crate) default_product: bool,
    pub(crate) codes: Values,
    pub(crate) subjects: Values,
    pub(crate) expression: Option<String>,
}

struct Call<'ast> {
    body: usize,
    arguments: Vec<Values>,
    default_product: bool,
    expression: &'ast dyn ToTokens,
}

#[derive(Default)]
struct Analysis<'ast> {
    sites: Vec<Site>,
    calls: Vec<Call<'ast>>,
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
struct Relay {
    category: Category,
    code: usize,
    subjects: Values,
    default_product: bool,
}

fn substitutes(values: &Values, arguments: &[Values]) -> Values {
    values
        .iter()
        .flat_map(|value| match value {
            Value::Parameter(index) => arguments.get(*index).cloned().unwrap_or_else(unknown),
            value => Values::from([value.clone()]),
        })
        .collect()
}

fn relays(analyses: &[Analysis<'_>]) -> Vec<BTreeSet<Relay>> {
    let mut routes = analyses
        .iter()
        .map(|analysis| {
            analysis
                .sites
                .iter()
                .flat_map(|site| {
                    site.codes.iter().filter_map(move |value| {
                        let Value::Parameter(code) = value else {
                            return None;
                        };
                        Some(Relay {
                            code: *code,
                            subjects: site.subjects.clone(),
                            category: site.category,
                            default_product: site.default_product,
                        })
                    })
                })
                .collect::<BTreeSet<_>>()
        })
        .collect::<Vec<_>>();
    loop {
        let mut changed = false;
        for (index, analysis) in analyses.iter().enumerate() {
            for call in &analysis.calls {
                let next = routes[call.body]
                    .iter()
                    .filter_map(|route| Some((route, call.arguments.get(route.code)?)))
                    .flat_map(|(route, codes)| {
                        let subjects = substitutes(&route.subjects, &call.arguments);
                        codes.iter().filter_map(move |value| match value {
                            Value::Parameter(code) => Some(Relay {
                                category: route.category,
                                code: *code,
                                subjects: subjects.clone(),
                                default_product: call.default_product && route.default_product,
                            }),
                            _ => None,
                        })
                    })
                    .collect::<Vec<_>>();
                for route in next {
                    changed |= routes[index].insert(route);
                }
            }
        }
        if !changed {
            return routes;
        }
    }
}

pub(super) fn collect(sources: &[Source], product: &ProductSelection) -> (Vec<Site>, Vec<String>) {
    let bodies = function_bodies(sources);
    let helpers = Helpers::index(&bodies);
    let definitions = Definitions::new(sources);
    let analyses = bodies
        .iter()
        .map(|body| {
            let mut collector = Collector::new(body, &helpers, &definitions, product);
            collector.typed_labels();
            collector.visit_block(body.block);
            collector.output
        })
        .collect::<Vec<_>>();
    let relays = relays(&analyses);
    let mut collected = Vec::new();
    for (body, analysis) in bodies.iter().zip(analyses) {
        for call in analysis.calls {
            // Several forwarding branches can reach the same constructor family
            // with the same first argument. Count one call to that family.
            let mut sites = Vec::<Site>::new();
            for relay in &relays[call.body] {
                let Some(codes) = call.arguments.get(relay.code) else {
                    continue;
                };
                let mut codes = codes.clone();
                codes.retain(|code| !matches!(code, Value::Parameter(_)));
                if codes.is_empty() {
                    continue;
                }
                let subjects = substitutes(&relay.subjects, &call.arguments);
                let included = call.default_product && relay.default_product;
                if let Some(site) = sites
                    .iter_mut()
                    .find(|site| site.category == relay.category && site.codes == codes)
                {
                    site.subjects.extend(subjects);
                    site.default_product |= included;
                } else {
                    sites.push(site(body, relay.category, included, codes, subjects, None));
                }
            }
            for site in &mut sites {
                if has_unresolved(&site.codes, &site.subjects) {
                    site.expression = Some(preview(&call.expression.to_token_stream().to_string()));
                }
            }
            collected.extend(sites);
        }
        collected.extend(analysis.sites);
    }
    (collected, definitions.host_codes().collect())
}

fn has_unresolved(codes: &Values, subjects: &Values) -> bool {
    codes
        .iter()
        .chain(subjects)
        .any(|value| !matches!(value, Value::Text(_)))
}

fn site(
    body: &Body<'_>,
    category: Category,
    default_product: bool,
    codes: Values,
    subjects: Values,
    expression: Option<String>,
) -> Site {
    Site {
        crate_name: package_name(&body.module[0]),
        file: body.path.to_owned(),
        symbol: body.symbol.clone(),
        category,
        default_product,
        codes,
        subjects,
        expression,
    }
}

fn scope(bindings: Bindings) -> Scope {
    let mut scope = Scope::default();
    scope.bind(bindings);
    scope
}

struct Collector<'a, 'ast> {
    body: &'a Body<'ast>,
    helpers: &'a Helpers,
    definitions: &'a Definitions<'ast>,
    product: &'a ProductSelection,
    default_product: bool,
    scopes: Vec<Scope>,
    output: Analysis<'ast>,
}

impl<'a, 'ast> Collector<'a, 'ast> {
    fn new(
        body: &'a Body<'ast>,
        helpers: &'a Helpers,
        definitions: &'a Definitions<'ast>,
        product: &'a ProductSelection,
    ) -> Self {
        let parameters = body
            .signature
            .inputs
            .iter()
            .filter_map(|argument| match argument {
                FnArg::Typed(argument) => Some(argument.pat.as_ref()),
                FnArg::Receiver(_) => None,
            })
            .enumerate()
            .filter_map(|(index, pattern)| match pattern {
                Pat::Ident(name) if name.mutability.is_none() && name.subpat.is_none() => Some((
                    name.ident.to_string(),
                    Values::from([Value::Parameter(index)]),
                )),
                _ => None,
            })
            .collect();
        let default_product = product.includes(&body.module[0])
            && product.includes_attrs(
                &body.module[0],
                body.parent_attributes
                    .iter()
                    .copied()
                    .chain(body.attributes),
            );
        Self {
            body,
            helpers,
            definitions,
            product,
            default_product,
            scopes: vec![scope(parameters)],
            output: Analysis::default(),
        }
    }

    fn resolver(&self) -> Resolver<'_, 'ast> {
        Resolver {
            module: &self.body.module,
            owner: self.body.owner.as_deref(),
            definitions: self.definitions,
            scopes: &self.scopes,
        }
    }

    fn owner(&self, path: &syn::Path) -> Option<Category> {
        let part = path.segments.last()?;
        let name = part.ident.to_string();
        if name == "Self" {
            Category::owner(self.body.owner.as_deref()?)
        } else {
            Category::owner(&name)
        }
    }

    fn forward(
        &mut self,
        target: usize,
        arguments: &syn::punctuated::Punctuated<Expr, syn::Token![,]>,
        expression: &'ast impl ToTokens,
    ) {
        let resolver = self.resolver();
        self.output.calls.push(Call {
            body: target,
            arguments: arguments
                .iter()
                .map(|expr| resolver.resolve(expr))
                .collect(),
            default_product: self.default_product,
            expression,
        });
    }

    fn constructor(
        &mut self,
        category: Category,
        code: Option<&Expr>,
        subject: Option<&Expr>,
        source: &impl ToTokens,
    ) {
        if category != Category::Generation
            && let (Some(code), Some(subject)) = (code, subject)
            && let Some(pairs) = self.resolver().paired(code, subject)
        {
            for (codes, subjects) in pairs {
                self.record(category, codes, subjects, source);
            }
            return;
        }
        let resolver = self.resolver();
        let codes = code.map_or_else(unknown, |expr| resolver.resolve(expr));
        let subjects = if category == Category::Generation {
            // GenerationError's second parameter belongs to its diagnostic.
            Values::new()
        } else {
            subject.map_or_else(unknown, |expr| resolver.resolve(expr))
        };
        self.record(category, codes, subjects, source);
    }

    fn record(
        &mut self,
        category: Category,
        codes: Values,
        subjects: Values,
        source: &impl ToTokens,
    ) {
        let expression = has_unresolved(&codes, &subjects)
            .then(|| preview(&source.to_token_stream().to_string()));
        self.output.sites.push(site(
            self.body,
            category,
            self.default_product,
            codes,
            subjects,
            expression,
        ));
    }

    /// These typed bridges assign labels before a caller reaches its constructor.
    fn typed_labels(&mut self) {
        let function = self.body.signature.ident.to_string();
        let (category, has_subject, remote) = match (
            self.body.module[0].as_str(),
            self.body.owner.as_deref(),
            function.as_str(),
        ) {
            ("crates/prisena-default-worker", None, "catalog_error_code") => {
                (Category::WorkerStartup, false, false)
            }
            ("crates/prisena-format-plugin-host", Some("FileReadLeaseErrorKind"), "code") => {
                (Category::Operation, false, false)
            }
            ("crates/prisena-format-plugin-contract", Some("Failure"), "operation_labels") => {
                (Category::Operation, true, true)
            }
            _ => return,
        };
        let previous = self.default_product;
        self.default_product &= !remote || self.product.remote_sources;
        if let Some(syn::Stmt::Expr(expression, None)) = self.body.block.stmts.last() {
            self.label_alternatives(category, has_subject, expression);
        }
        self.default_product = previous;
    }

    fn label_alternatives(&mut self, category: Category, has_subject: bool, expression: &Expr) {
        match expression {
            Expr::Match(matched) => {
                for arm in &matched.arms {
                    self.with_attrs(&arm.attrs, |this| {
                        this.label_alternatives(category, has_subject, &arm.body);
                    });
                }
            }
            Expr::Block(block) => {
                if let Some(syn::Stmt::Expr(tail, None)) = block.block.stmts.last() {
                    self.label_alternatives(category, has_subject, tail);
                }
            }
            Expr::Tuple(pair) if has_subject => {
                self.constructor(category, pair.elems.first(), pair.elems.iter().nth(1), pair);
            }
            _ if has_subject => self.constructor(category, None, None, expression),
            _ => {
                let codes = self.resolver().resolve(expression);
                let unresolved = codes.iter().any(|value| !matches!(value, Value::Text(_)));
                self.output.sites.push(site(
                    self.body,
                    category,
                    self.default_product,
                    codes,
                    Values::new(),
                    unresolved.then(|| preview(&expression.to_token_stream().to_string())),
                ));
            }
        }
    }

    fn with_attrs(&mut self, attributes: &[Attribute], visit: impl FnOnce(&mut Self)) {
        if production(attributes) {
            let previous = self.default_product;
            self.default_product &= self
                .product
                .includes_attrs(&self.body.module[0], attributes);
            visit(self);
            self.default_product = previous;
        }
    }
}

impl<'ast> Visit<'ast> for Collector<'_, 'ast> {
    fn visit_item(&mut self, _: &'ast Item) {}

    fn visit_block(&mut self, block: &'ast syn::Block) {
        self.scopes.push(Scope::default());
        visit::visit_block(self, block);
        self.scopes.pop();
    }

    fn visit_local(&mut self, local: &'ast syn::Local) {
        self.with_attrs(&local.attrs, |this| visit::visit_local(this, local));
        if production(&local.attrs) {
            let expression = local.init.as_ref().map(|init| init.expr.as_ref());
            let resolver = self.resolver();
            let assignments = resolver.assignments(&local.pat, expression);
            let paired = expression.and_then(|expr| resolver.pair_assignment(&local.pat, expr));
            let scope = self.scopes.last_mut().unwrap();
            scope.bind(assignments);
            if let Some(pair) = paired {
                scope.bind_pair(pair);
            }
        }
    }

    fn visit_arm(&mut self, arm: &'ast syn::Arm) {
        self.with_attrs(&arm.attrs, |this| {
            this.scopes
                .push(scope(this.resolver().assignments(&arm.pat, None)));
            visit::visit_arm(this, arm);
            this.scopes.pop();
        });
    }

    fn visit_expr_block(&mut self, block: &'ast syn::ExprBlock) {
        self.with_attrs(&block.attrs, |this| visit::visit_expr_block(this, block));
    }

    fn visit_expr_match(&mut self, expression: &'ast syn::ExprMatch) {
        self.with_attrs(&expression.attrs, |this| {
            visit::visit_expr_match(this, expression)
        });
    }

    fn visit_expr_closure(&mut self, closure: &'ast syn::ExprClosure) {
        self.with_attrs(&closure.attrs, |this| {
            let bindings = closure
                .inputs
                .iter()
                .flat_map(|pattern| this.resolver().assignments(pattern, None))
                .collect();
            this.scopes.push(scope(bindings));
            visit::visit_expr_closure(this, closure);
            this.scopes.pop();
        });
    }

    fn visit_expr_if(&mut self, branch: &'ast syn::ExprIf) {
        self.with_attrs(&branch.attrs, |this| {
            this.visit_expr(&branch.cond);
            let bindings = if let Expr::Let(condition) = branch.cond.as_ref() {
                this.resolver()
                    .assignments(&condition.pat, Some(&condition.expr))
            } else {
                Bindings::new()
            };
            let parent = this.default_product;
            let condition = this
                .product
                .cfg_expression(&this.body.module[0], &branch.cond);
            this.default_product = parent && condition != Some(false);
            this.scopes.push(scope(bindings));
            this.visit_block(&branch.then_branch);
            this.scopes.pop();
            if let Some((_, other)) = &branch.else_branch {
                this.default_product = parent && condition != Some(true);
                this.visit_expr(other);
            }
            this.default_product = parent;
        });
    }

    fn visit_expr_call(&mut self, call: &'ast syn::ExprCall) {
        self.with_attrs(&call.attrs, |this| {
            if let Some(path) = expr_path(&call.func) {
                let mut segments = path.segments.iter().rev();
                if let (Some(method), Some(owner)) = (segments.next(), segments.next())
                    && matches!(method.ident.to_string().as_str(), "new" | "from_cause")
                    && let Some(category) = (if owner.ident == "Self" {
                        this.body.owner.as_deref().and_then(Category::owner)
                    } else {
                        Category::owner(&owner.ident.to_string())
                    })
                {
                    this.constructor(category, call.args.first(), call.args.iter().nth(1), call);
                } else if let Some(target) = this.helpers.resolve(this.body, path) {
                    this.forward(target, &call.args, call);
                }
            }
            visit::visit_expr_call(this, call);
        });
    }

    fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
        self.with_attrs(&call.attrs, |this| {
            if call.method == "map_failure_with_cause" {
                this.constructor(
                    Category::Adapter,
                    call.args.first(),
                    call.args.iter().nth(1),
                    call,
                );
            } else if expr_path(&call.receiver).is_some_and(|path| path.is_ident("self"))
                && let Some(target) = this.helpers.method(this.body, &call.method)
            {
                this.forward(target, &call.args, call);
            }
            visit::visit_expr_method_call(this, call);
        });
    }

    fn visit_expr_struct(&mut self, value: &'ast syn::ExprStruct) {
        self.with_attrs(&value.attrs, |this| {
            if let Some(category) = this.owner(&value.path)
                && !(value.path.is_ident("Self") && this.body.signature.ident == "new")
            {
                let field = |name: &str| {
                    value.fields.iter().find_map(|field| match &field.member {
                        Member::Named(field_name) if field_name == name => Some(&field.expr),
                        _ => None,
                    })
                };
                this.constructor(category, field("code"), field("subject"), value);
            }
            visit::visit_expr_struct(this, value);
        });
    }

    fn visit_macro(&mut self, mac: &'ast syn::Macro) {
        for category in macro_constructors(mac.tokens.clone()) {
            self.constructor(category, None, None, mac);
        }
    }
}

/// Macro expansion belongs to the compiler. Report visible constructors
/// inside token groups without treating arbitrary type mentions as failures.
fn macro_constructors(tokens: proc_macro2::TokenStream) -> BTreeSet<Category> {
    use proc_macro2::{Delimiter, TokenTree};
    let tokens = tokens.into_iter().collect::<Vec<_>>();
    let mut found = BTreeSet::new();
    for (index, token) in tokens.iter().enumerate() {
        match token {
            TokenTree::Ident(owner) => {
                let Some(category) = Category::owner(&owner.to_string()) else {
                    continue;
                };
                let tail = &tokens[index + 1..];
                let constructor = match tail {
                    [
                        TokenTree::Punct(first),
                        TokenTree::Punct(second),
                        TokenTree::Ident(method),
                        ..,
                    ] => {
                        first.as_char() == ':'
                            && second.as_char() == ':'
                            && matches!(method.to_string().as_str(), "new" | "from_cause")
                    }
                    [TokenTree::Group(group), ..] => group.delimiter() == Delimiter::Brace,
                    _ => false,
                };
                if constructor {
                    found.insert(category);
                }
            }
            TokenTree::Group(group) => found.extend(macro_constructors(group.stream())),
            _ => {}
        }
    }
    found
}
