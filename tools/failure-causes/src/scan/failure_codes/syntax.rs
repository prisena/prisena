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
            "NativeWorkerError"
            | "NativeWorkerProcessError"
            | "StartupAdmissionDiagnostic"
            | "StartFailure" => Some(Self::WorkerStartup),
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
    local_symbol: Option<String>,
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

pub(super) struct DeclaredCode {
    pub code: String,
    pub package: &'static str,
    pub category: Category,
}

pub(super) fn collect(
    sources: &[Source],
    product: &ProductSelection,
) -> (Vec<Site>, Vec<DeclaredCode>) {
    let bodies = function_bodies(sources);
    let helpers = Helpers::index(&bodies);
    let definitions = Definitions::new(sources, product);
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
                if let Some(symbol) = &call.local_symbol {
                    site.symbol.clone_from(symbol);
                }
                if has_unresolved(&site.codes, &site.subjects) {
                    site.expression = Some(preview(&call.expression.to_token_stream().to_string()));
                }
            }
            collected.extend(sites);
        }
        collected.extend(analysis.sites);
    }
    let declarations = [
        ("SelectedHostErrorCode", "prisena-core", Category::Host),
        (
            "StartupAdmissionDiagnosticCode",
            "prisena-format-plugin-contract",
            Category::WorkerStartup,
        ),
    ]
    .into_iter()
    .flat_map(|(name, package, category)| {
        definitions.wire_codes(name).map(move |code| DeclaredCode {
            code,
            package,
            category,
        })
    })
    .collect();
    (collected, declarations)
}

fn unbind_parameters(values: &mut Values) {
    if values
        .iter()
        .any(|value| matches!(value, Value::Parameter(_)))
    {
        values.retain(|value| !matches!(value, Value::Parameter(_)));
        values.insert(Value::Unknown);
    }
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
    module_imports_visible: bool,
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
        let default_product = product.includes_module(&body.module)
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
            module_imports_visible: true,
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
            masked: None,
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
        in_default_product: bool,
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
            default_product: self.default_product && in_default_product,
            expression,
            local_symbol: None,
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
    fn visit_item(&mut self, item: &'ast Item) {
        let Item::Fn(function) = item else { return };
        if !production(&function.attrs) {
            return;
        }
        // A block item cannot borrow the containing function's local values.
        let body = Body {
            path: self.body.path,
            module: self.body.module.clone(),
            symbol: format!("{}::{}", self.body.symbol, function.sig.ident),
            owner: None,
            origin_only: false,
            parent_attributes: Vec::new(),
            attributes: &function.attrs,
            signature: &function.sig,
            block: &function.block,
        };
        let mut local = Collector::new(&body, self.helpers, self.definitions, self.product);
        local.default_product &= self.default_product;
        local.module_imports_visible = self.module_imports_visible;
        local.visit_block(&function.block);
        for mut site in local.output.sites {
            // Block items have a different parameter namespace. Keep dynamic
            // parameters unresolved without adding them to the parent's relay.
            unbind_parameters(&mut site.codes);
            unbind_parameters(&mut site.subjects);
            self.output.sites.push(site);
        }
        for mut call in local.output.calls {
            call.local_symbol.get_or_insert_with(|| body.symbol.clone());
            for value in &mut call.arguments {
                unbind_parameters(value);
            }
            self.output.calls.push(call);
        }
    }

    fn visit_block(&mut self, block: &'ast syn::Block) {
        // A local import or glob can shadow a module import for the entire
        // block. Infer only the alias chains we can resolve at module scope.
        let previous = self.module_imports_visible;
        self.module_imports_visible &= !block.stmts.iter().any(|statement| {
            matches!(statement, syn::Stmt::Item(Item::Use(item)) if production(&item.attrs))
        });
        let locals = block
            .stmts
            .iter()
            .filter_map(|statement| {
                if let syn::Stmt::Item(Item::Fn(function)) = statement
                    && production(&function.attrs)
                {
                    return Some((function.sig.ident.to_string(), unknown()));
                }
                None
            })
            .collect();
        self.scopes.push(scope(locals));
        visit::visit_block(self, block);
        self.scopes.pop();
        self.module_imports_visible = previous;
    }

    fn visit_local(&mut self, local: &'ast syn::Local) {
        self.with_attrs(&local.attrs, |this| visit::visit_local(this, local));
        if production(&local.attrs) {
            let expression = local.init.as_ref().map(|init| init.expr.as_ref());
            let resolver = self.resolver();
            let mut assignments = resolver.assignments(&local.pat, expression);
            let conditional = local.attrs.iter().any(|attr| attr.path().is_ident("cfg"));
            let mut pairs = Vec::new();
            if conditional {
                // Both configurations contribute to the inventory. Retain the
                // current label for builds that omit a conditional rebinding.
                for (name, values) in &mut assignments {
                    values.extend(resolver.binding(name).cloned().unwrap_or_else(unknown));
                }
            } else if let Some(expression) = expression {
                pairs.extend(resolver.rebind_subject(&local.pat, expression));
                pairs.extend(resolver.pair_assignment(&local.pat, expression));
            }
            let scope = self.scopes.last_mut().unwrap();
            scope.bind(assignments);
            for pair in pairs {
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

    fn visit_expr_for_loop(&mut self, expression: &'ast syn::ExprForLoop) {
        self.with_attrs(&expression.attrs, |this| {
            this.visit_expr(&expression.expr);
            this.scopes
                .push(scope(this.resolver().assignments(&expression.pat, None)));
            this.visit_block(&expression.body);
            this.scopes.pop();
        });
    }

    fn visit_expr_while(&mut self, expression: &'ast syn::ExprWhile) {
        self.with_attrs(&expression.attrs, |this| {
            this.visit_expr(&expression.cond);
            let bindings = if let Expr::Let(condition) = expression.cond.as_ref() {
                this.resolver().assignments(&condition.pat, None)
            } else {
                Bindings::new()
            };
            this.scopes.push(scope(bindings));
            this.visit_block(&expression.body);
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
                    && let Some(category) = (if owner.ident == "WorkerDescription"
                        && method.ident == "unavailable"
                    {
                        Some(Category::WorkerStartup)
                    } else if matches!(method.ident.to_string().as_str(), "new" | "from_cause") {
                        if owner.ident == "Self" {
                            this.body.owner.as_deref().and_then(Category::owner)
                        } else {
                            Category::owner(&owner.ident.to_string())
                        }
                    } else {
                        None
                    })
                {
                    this.constructor(category, call.args.first(), call.args.iter().nth(1), call);
                } else if !path.get_ident().is_some_and(|name| {
                    this.scopes
                        .iter()
                        .any(|scope| scope.bindings.contains_key(&name.to_string()))
                }) && let Some((target, in_default_product)) = this
                    .helpers
                    .resolve(this.body, path)
                    .map(|target| (target, true))
                    .or_else(|| {
                        if this.module_imports_visible {
                            this.definitions
                                .imported_helper(this.helpers, this.body, path)
                        } else {
                            None
                        }
                    })
                {
                    this.forward(target, in_default_product, &call.args, call);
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
                this.forward(target, true, &call.args, call);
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
        // The macro's internal scope is opaque. Literal arguments can still be
        // read directly without borrowing bindings from outside the expansion.
        macro_constructors(
            mac.tokens.clone(),
            self.definitions,
            &mut |category, code, subject| {
                let codes = code.map_or_else(unknown, |code| Values::from([Value::Text(code)]));
                let subjects = if category == Category::Generation {
                    Values::new()
                } else {
                    subject.map_or_else(unknown, |subject| Values::from([Value::Text(subject)]))
                };
                self.record(category, codes, subjects, mac);
            },
        );
    }
}

/// Read visible call arguments inside macro token groups without expanding the
/// macro. Computed arguments and struct bodies remain separately unresolved.
fn macro_constructors(
    tokens: proc_macro2::TokenStream,
    definitions: &Definitions<'_>,
    report: &mut impl FnMut(Category, Option<String>, Option<String>),
) {
    use proc_macro2::{Delimiter, TokenTree};
    use syn::parse::Parser;
    let tokens = tokens.into_iter().collect::<Vec<_>>();
    for (index, token) in tokens.iter().enumerate() {
        match token {
            TokenTree::Ident(owner) => {
                let Some(category) = Category::owner(&owner.to_string()) else {
                    continue;
                };
                let tail = &tokens[index + 1..];
                match tail {
                    [
                        TokenTree::Punct(first),
                        TokenTree::Punct(second),
                        TokenTree::Ident(method),
                        TokenTree::Group(arguments),
                        ..,
                    ] if first.as_char() == ':'
                        && second.as_char() == ':'
                        && matches!(method.to_string().as_str(), "new" | "from_cause")
                        && arguments.delimiter() == Delimiter::Parenthesis =>
                    {
                        let parsed =
                            syn::punctuated::Punctuated::<Expr, syn::Token![,]>::parse_terminated
                                .parse2(arguments.stream())
                                .ok();
                        let label_at = |index: usize| match parsed.as_ref()?.iter().nth(index)? {
                            Expr::Lit(expr) => match &expr.lit {
                                syn::Lit::Str(value) => Some(value.value()),
                                _ => None,
                            },
                            Expr::Path(expr) if index == 0 && expr.qself.is_none() => {
                                definitions.wire_label(&expr.path)
                            }
                            _ => None,
                        };
                        report(category, label_at(0), label_at(1));
                    }
                    [TokenTree::Group(group), ..] if group.delimiter() == Delimiter::Brace => {
                        report(category, None, None);
                    }
                    _ => {}
                }
            }
            TokenTree::Group(group) => macro_constructors(group.stream(), definitions, report),
            _ => {}
        }
    }
}
