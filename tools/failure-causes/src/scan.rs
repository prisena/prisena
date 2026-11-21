use std::collections::{BTreeMap, BTreeSet};

use quote::ToTokens;
use syn::punctuated::Punctuated;
use syn::spanned::Spanned;
use syn::visit::{self, Visit};
use syn::{
    Attribute, Block, Expr, FnArg, ImplItem, Item, Meta, Pat, Signature, Token, TraitItem, Type,
};

pub(super) mod failure_codes;

pub(super) struct Source {
    pub path: String,
    pub module: Vec<String>,
    pub attributes: Vec<Attribute>,
    pub items: Vec<Item>,
}

#[derive(Debug)]
pub(super) struct Finding {
    pub key: String,
    pub line: usize,
    pub input: String,
    pub mapping: String,
}

pub(super) struct MissingTrackCaller {
    pub path: String,
    pub line: usize,
    pub symbol: String,
    pub deferred_body: bool,
}

#[derive(Default)]
pub(super) struct Findings {
    pub discarded_causes: Vec<Finding>,
    pub missing_track_caller: Vec<MissingTrackCaller>,
}

impl Finding {
    pub fn path(&self) -> &str {
        self.key.split('\t').next().unwrap()
    }

    pub fn symbol(&self) -> &str {
        self.key.split('\t').nth(1).unwrap()
    }
}

struct Body<'a> {
    path: &'a str,
    module: Vec<String>,
    symbol: String,
    owner: Option<String>,
    origin_only: bool,
    parent_attributes: Vec<&'a Attribute>,
    attributes: &'a [Attribute],
    signature: &'a Signature,
    block: &'a Block,
}

impl Body<'_> {
    fn key(&self) -> Vec<String> {
        self.module
            .iter()
            .chain(&self.owner)
            .cloned()
            .chain([self.signature.ident.to_string()])
            .collect()
    }

    fn forwards_failure_labels(&self, call: &syn::ExprCall) -> bool {
        let Some(path) = expr_path(&call.func) else {
            return false;
        };
        let mut tail = path.segments.iter().rev();
        let Some(constructor) = tail.next() else {
            return false;
        };
        let Some(owner) = tail.next() else {
            return false;
        };
        constructor.ident == "new"
            && (owner.ident == "AdapterFailure"
                || (owner.ident == "Self" && self.owner.as_deref() == Some("AdapterFailure")))
            && call.args.len() == 2
            && call.args.iter().all(|arg| self.direct_parameter(arg))
    }

    fn direct_parameter(&self, expr: &Expr) -> bool {
        let expr = match expr {
            Expr::Reference(reference) => &reference.expr,
            other => other,
        };
        let Some(name) = expr_path(expr).and_then(syn::Path::get_ident) else {
            return false;
        };
        self.signature.inputs.iter().any(|argument| {
            matches!(argument, FnArg::Typed(parameter)
                if matches!(parameter.pat.as_ref(), Pat::Ident(pattern) if pattern.ident == *name))
        })
    }
}

fn bodies<'a>(
    path: &'a str,
    module: &[String],
    items: &'a [Item],
    inherited: &[&'a Attribute],
    output: &mut Vec<Body<'a>>,
) {
    let prefix = module[1..].join("::");
    for item in items {
        match item {
            Item::Fn(function) if production(&function.attrs) => output.push(Body {
                path,
                module: module.to_vec(),
                symbol: symbol(&prefix, &function.sig.ident.to_string()),
                owner: None,
                origin_only: false,
                parent_attributes: inherited.to_vec(),
                attributes: &function.attrs,
                signature: &function.sig,
                block: &function.block,
            }),
            Item::Impl(implementation) if production(&implementation.attrs) => {
                let ty = implementation.self_ty.to_token_stream().to_string();
                let owner = match implementation.self_ty.as_ref() {
                    Type::Path(path) => {
                        path.path.segments.last().map(|part| part.ident.to_string())
                    }
                    _ => None,
                };
                let context = match &implementation.trait_ {
                    Some((_, trait_path, _)) => {
                        format!("<{ty} as {}>", trait_path.to_token_stream())
                    }
                    None => ty,
                };
                for item in &implementation.items {
                    if let ImplItem::Fn(function) = item
                        && production(&function.attrs)
                    {
                        output.push(Body {
                            path,
                            module: module.to_vec(),
                            symbol: symbol(
                                &symbol(&prefix, &context),
                                &function.sig.ident.to_string(),
                            ),
                            owner: owner.clone(),
                            origin_only: false,
                            parent_attributes: inherited
                                .iter()
                                .copied()
                                .chain(&implementation.attrs)
                                .collect(),
                            attributes: &function.attrs,
                            signature: &function.sig,
                            block: &function.block,
                        });
                    }
                }
            }
            Item::Trait(definition) if production(&definition.attrs) => {
                let owner = definition.ident.to_string();
                for item in &definition.items {
                    if let TraitItem::Fn(function) = item
                        && let Some(block) = &function.default
                        && production(&function.attrs)
                    {
                        output.push(Body {
                            path,
                            module: module.to_vec(),
                            symbol: symbol(
                                &symbol(&prefix, &owner),
                                &function.sig.ident.to_string(),
                            ),
                            owner: Some(owner.clone()),
                            // Trait defaults are part of the Origin rule. Keep
                            // the existing discarded-cause ledger's scope.
                            origin_only: true,
                            parent_attributes: inherited
                                .iter()
                                .copied()
                                .chain(&definition.attrs)
                                .collect(),
                            attributes: &function.attrs,
                            signature: &function.sig,
                            block,
                        });
                    }
                }
            }
            Item::Mod(child) if production(&child.attrs) => {
                if let Some((_, items)) = &child.content {
                    let mut namespace = module.to_vec();
                    namespace.push(child.ident.to_string());
                    let attributes = inherited
                        .iter()
                        .copied()
                        .chain(&child.attrs)
                        .collect::<Vec<_>>();
                    bodies(path, &namespace, items, &attributes, output);
                }
            }
            _ => {}
        }
    }
}

fn symbol(prefix: &str, name: &str) -> String {
    if prefix.is_empty() {
        name.to_owned()
    } else {
        format!("{prefix}::{name}")
    }
}

/// Only configurations known to be absent outside tests are excluded.
/// Feature and platform conditionals are unknown and are scanned.
pub(super) fn production(attributes: &[Attribute]) -> bool {
    attributes.iter().all(|attribute| {
        let path = attribute.path();
        if path
            .segments
            .last()
            .is_some_and(|part| part.ident == "test")
        {
            return false;
        }
        if path.is_ident("cfg")
            && let Ok(condition) = attribute.parse_args::<Meta>()
        {
            return cfg_without_tests(&condition) != Some(false);
        }
        true
    })
}

fn cfg_without_tests(condition: &Meta) -> Option<bool> {
    cfg_value(condition, &|condition| {
        matches!(condition, Meta::Path(path) if path.is_ident("test")).then_some(false)
    })
}

fn cfg_value(condition: &Meta, leaf: &impl Fn(&Meta) -> Option<bool>) -> Option<bool> {
    let Meta::List(list) = condition else {
        return leaf(condition);
    };
    let args = list
        .parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)
        .ok()?;
    if list.path.is_ident("not") && args.len() == 1 {
        return cfg_value(&args[0], leaf).map(|value| !value);
    }
    let decisive = if list.path.is_ident("any") {
        true
    } else if list.path.is_ident("all") {
        false
    } else {
        return None;
    };
    let mut unknown = false;
    for condition in &args {
        let value = cfg_value(condition, leaf);
        if value == Some(decisive) {
            return value;
        }
        unknown |= value.is_none();
    }
    (!unknown).then_some(!decisive)
}

fn expression_is_production(expr: &Expr) -> bool {
    let attrs = match expr {
        Expr::Async(node) => &node.attrs,
        Expr::Block(node) => &node.attrs,
        Expr::Call(node) => &node.attrs,
        Expr::Closure(node) => &node.attrs,
        Expr::If(node) => &node.attrs,
        Expr::Macro(node) => &node.attrs,
        Expr::Match(node) => &node.attrs,
        Expr::MethodCall(node) => &node.attrs,
        Expr::Return(node) => &node.attrs,
        Expr::Try(node) => &node.attrs,
        _ => return true,
    };
    production(attrs)
}

struct Helpers {
    by_name: BTreeMap<Vec<String>, Option<usize>>,
    discarded: BTreeSet<(usize, usize)>,
    receivers: BTreeSet<usize>,
}

impl Helpers {
    fn index(bodies: &[Body<'_>]) -> Self {
        let mut helpers = Self {
            by_name: BTreeMap::new(),
            discarded: BTreeSet::new(),
            receivers: BTreeSet::new(),
        };
        for (index, body) in bodies.iter().enumerate() {
            if body.origin_only {
                continue;
            }
            helpers
                .by_name
                .entry(body.key())
                .and_modify(|value| *value = None)
                .or_insert(Some(index));
            if body.signature.receiver().is_some() {
                helpers.receivers.insert(index);
            }
        }
        helpers
    }

    fn new(bodies: &[Body<'_>]) -> Self {
        let mut helpers = Self::index(bodies);
        // An input dropped by a helper also counts as dropped when a caller
        // passes it straight through. Repeat until the known set stops growing.
        loop {
            let previous = helpers.discarded.len();
            for (index, body) in bodies.iter().enumerate() {
                if body.origin_only || body.signature.inputs.is_empty() {
                    continue;
                }
                let mut usage = Uses::new(body, &helpers);
                usage.visit_block(body.block);
                let dropped = body
                    .signature
                    .inputs
                    .iter()
                    .filter_map(|argument| match argument {
                        FnArg::Typed(argument) => Some(argument.pat.as_ref()),
                        FnArg::Receiver(_) => None,
                    })
                    .enumerate()
                    .filter_map(|(parameter, pattern)| {
                        discards(pattern, &usage.names).then_some((index, parameter))
                    })
                    .collect::<Vec<_>>();
                helpers.discarded.extend(dropped);
            }
            if helpers.discarded.len() == previous {
                return helpers;
            }
        }
    }

    fn resolve(&self, body: &Body<'_>, path: &syn::Path) -> Option<usize> {
        let key = relative_key(&body.module, body.owner.as_deref(), path)?;
        self.by_name.get(&key).copied().flatten()
    }

    fn method(&self, body: &Body<'_>, name: &syn::Ident) -> Option<usize> {
        let mut key = body.module.clone();
        key.push(body.owner.clone()?);
        key.push(name.to_string());
        self.by_name.get(&key).copied().flatten()
    }
}

fn relative_key(module: &[String], owner: Option<&str>, path: &syn::Path) -> Option<Vec<String>> {
    if path.leading_colon.is_some() {
        return None;
    }
    let mut key = module.to_vec();
    let mut components = path
        .segments
        .iter()
        .map(|part| part.ident.to_string())
        .peekable();
    match components.peek().map(String::as_str) {
        Some("crate") => {
            key.truncate(1);
            components.next();
        }
        Some("self") => {
            components.next();
        }
        Some("Self") => {
            key.push(owner?.to_owned());
            components.next();
        }
        Some("super") => {
            while components.peek().is_some_and(|name| name == "super") {
                if key.len() <= 1 {
                    return None;
                }
                key.pop();
                components.next();
            }
        }
        _ => {}
    }
    key.extend(components);
    Some(key)
}

fn expr_path(expr: &Expr) -> Option<&syn::Path> {
    match expr {
        Expr::Path(path) if path.qself.is_none() => Some(&path.path),
        Expr::Paren(paren) => expr_path(&paren.expr),
        Expr::Group(group) => expr_path(&group.expr),
        _ => None,
    }
}

fn discards(pattern: &Pat, used: &BTreeSet<String>) -> bool {
    match pattern {
        Pat::Wild(_) => true,
        Pat::Ident(identifier) => {
            identifier.subpat.is_none() && !used.contains(&identifier.ident.to_string())
        }
        Pat::Paren(pattern) => discards(&pattern.pat, used),
        Pat::Type(pattern) => discards(&pattern.pat, used),
        // A typed/destructuring pattern already selects a category of error.
        _ => false,
    }
}

struct Uses<'a, 'ast> {
    scope: &'a Body<'ast>,
    helpers: &'a Helpers,
    names: BTreeSet<String>,
}

impl<'a, 'ast> Uses<'a, 'ast> {
    fn new(scope: &'a Body<'ast>, helpers: &'a Helpers) -> Self {
        Self {
            scope,
            helpers,
            names: BTreeSet::new(),
        }
    }
}

impl<'ast> Visit<'ast> for Uses<'_, 'ast> {
    fn visit_item(&mut self, _: &'ast Item) {}

    fn visit_arm(&mut self, arm: &'ast syn::Arm) {
        if production(&arm.attrs) {
            visit::visit_arm(self, arm);
        }
    }

    fn visit_local(&mut self, local: &'ast syn::Local) {
        if production(&local.attrs)
            && !matches!((&local.pat, &local.init), (Pat::Wild(_), Some(init)) if expr_path(&init.expr).is_some())
        {
            visit::visit_local(self, local);
        }
    }

    fn visit_expr(&mut self, expr: &'ast Expr) {
        if expression_is_production(expr) {
            visit::visit_expr(self, expr);
        }
    }

    fn visit_expr_path(&mut self, expression: &'ast syn::ExprPath) {
        if let Some(name) = expression.path.get_ident() {
            self.names.insert(name.to_string());
        }
    }

    fn visit_expr_call(&mut self, call: &'ast syn::ExprCall) {
        if let Some(path) = expr_path(&call.func) {
            if path.is_ident("drop")
                || matches!(
                    path.to_token_stream().to_string().as_str(),
                    "std :: mem :: drop" | "core :: mem :: drop"
                )
            {
                return;
            }
            if let Some(helper) = self.helpers.resolve(self.scope, path) {
                let offset = usize::from(self.helpers.receivers.contains(&helper));
                for (argument, expression) in call.args.iter().enumerate() {
                    if argument < offset
                        || !self
                            .helpers
                            .discarded
                            .contains(&(helper, argument - offset))
                    {
                        self.visit_expr(expression);
                    }
                }
                return;
            }
        }
        visit::visit_expr_call(self, call);
    }

    fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
        if expr_path(&call.receiver).is_some_and(|path| path.is_ident("self"))
            && let Some(helper) = self.helpers.method(self.scope, &call.method)
        {
            for (argument, expression) in call.args.iter().enumerate() {
                if !self.helpers.discarded.contains(&(helper, argument)) {
                    self.visit_expr(expression);
                }
            }
            return;
        }
        visit::visit_expr_method_call(self, call);
    }

    fn visit_stmt_macro(&mut self, statement: &'ast syn::StmtMacro) {
        if production(&statement.attrs) {
            self.visit_macro(&statement.mac);
        }
    }

    fn visit_macro(&mut self, mac: &'ast syn::Macro) {
        let formatting = mac.path.segments.last().is_some_and(|part| {
            matches!(
                part.ident.to_string().as_str(),
                "format"
                    | "format_args"
                    | "write"
                    | "writeln"
                    | "panic"
                    | "print"
                    | "println"
                    | "eprint"
                    | "eprintln"
            )
        });
        macro_arguments(mac.tokens.clone(), formatting, &mut self.names);
    }
}

fn macro_arguments(
    tokens: proc_macro2::TokenStream,
    formatting: bool,
    names: &mut BTreeSet<String>,
) {
    use proc_macro2::TokenTree;
    for token in tokens {
        match token {
            TokenTree::Ident(name) => {
                names.insert(name.to_string());
            }
            TokenTree::Group(group) => macro_arguments(group.stream(), formatting, names),
            TokenTree::Literal(literal) if formatting => {
                if let Ok(text) = syn::parse2::<syn::LitStr>(TokenTree::Literal(literal).into()) {
                    let text = text.value();
                    let mut parts = text.split('{');
                    parts.next();
                    while let Some(part) = parts.next() {
                        if part.is_empty() {
                            // An escaped opening brace consumes the next part.
                            parts.next();
                        } else if let Some((name, _)) = part.split_once([':', '}']) {
                            names.insert(name.to_owned());
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

fn function_bodies(sources: &[Source]) -> Vec<Body<'_>> {
    let mut scans = Vec::new();
    for source in sources {
        let inherited = source.attributes.iter().collect::<Vec<_>>();
        bodies(
            &source.path,
            &source.module,
            &source.items,
            &inherited,
            &mut scans,
        );
    }
    scans
}

pub(super) fn findings(sources: &[Source]) -> Findings {
    let scans = function_bodies(sources);
    let helpers = Helpers::new(&scans);
    let mut findings = Findings::default();
    let mut multiplicity = BTreeMap::new();
    for scope in &scans {
        let mut scanner = Scanner {
            scope,
            helpers: &helpers,
            container: Vec::new(),
            deferred_body: scope.signature.asyncness.is_some(),
            multiplicity: &mut multiplicity,
            findings: &mut findings,
        };
        scanner.visit_block(scope.block);
    }
    findings
        .discarded_causes
        .sort_by(|left, right| left.key.cmp(&right.key));
    findings
}

struct Scanner<'a, 'ast> {
    scope: &'a Body<'ast>,
    helpers: &'a Helpers,
    container: Vec<String>,
    deferred_body: bool,
    multiplicity: &'a mut BTreeMap<String, usize>,
    findings: &'a mut Findings,
}

impl Scanner<'_, '_> {
    fn record(
        &mut self,
        kind: &str,
        location: proc_macro2::Span,
        input: &Expr,
        mapping: &impl ToTokens,
    ) {
        if self.scope.origin_only {
            return;
        }
        let input = input.to_token_stream().to_string();
        let mapping = mapping.to_token_stream().to_string();
        // Use a stable byte hash of the tokenized site, including its source
        // operand and mapping. Whitespace, comments and line offsets are not
        // Rust tokens. Identical occurrences still require separate entries.
        let identity = format!("{}\0{input}\0{mapping}", self.container.join("\0"));
        let hash = identity.bytes().fold(0xcbf29ce484222325_u64, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3)
        });
        let key = format!(
            "{}\t{}\t{kind}:{hash:016x}",
            self.scope.path, self.scope.symbol
        );
        let count = self.multiplicity.entry(key.clone()).or_default();
        *count += 1;
        self.findings.discarded_causes.push(Finding {
            key: format!("{key}:{}", *count),
            line: location.start().line,
            input: preview(&input),
            mapping: preview(&mapping),
        });
    }

    fn ignores(&self, pattern: &Pat, guard: Option<&Expr>, body: &Expr) -> bool {
        let mut usage = Uses::new(self.scope, self.helpers);
        usage.visit_expr(body);
        if let Some(guard) = guard {
            usage.visit_expr(guard);
        }
        discards(pattern, &usage.names)
    }
}

fn preview(value: &str) -> String {
    value
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(300)
        .collect()
}

fn error_pattern(pattern: &Pat) -> Option<&Pat> {
    match pattern {
        Pat::TupleStruct(error)
            if error
                .path
                .segments
                .last()
                .is_some_and(|part| part.ident == "Err")
                && error.elems.len() == 1 =>
        {
            error.elems.first().filter(|pattern| {
                // Unqualified constants are parsed as identifiers. In these
                // branches the condition is already a named category.
                let Pat::Ident(name) = pattern else {
                    return true;
                };
                let name = name.ident.to_string();
                !name.chars().any(char::is_uppercase) || name.chars().any(char::is_lowercase)
            })
        }
        Pat::Paren(pattern) => error_pattern(&pattern.pat),
        _ => None,
    }
}

impl<'ast> Visit<'ast> for Scanner<'_, 'ast> {
    fn visit_item(&mut self, _: &'ast Item) {}

    fn visit_expr(&mut self, expr: &'ast Expr) {
        if expression_is_production(expr) {
            let inherited = self.deferred_body;
            self.deferred_body |= matches!(expr, Expr::Closure(_) | Expr::Async(_));
            visit::visit_expr(self, expr);
            self.deferred_body = inherited;
        }
    }

    fn visit_local(&mut self, local: &'ast syn::Local) {
        if production(&local.attrs) {
            self.container.push(local.pat.to_token_stream().to_string());
            visit::visit_local(self, local);
            self.container.pop();
        }
    }

    fn visit_expr_call(&mut self, call: &'ast syn::ExprCall) {
        if self.scope.forwards_failure_labels(call)
            && (self.deferred_body
                || !self
                    .scope
                    .attributes
                    .iter()
                    .any(|attr| attr.path().is_ident("track_caller")))
        {
            self.findings.missing_track_caller.push(MissingTrackCaller {
                path: self.scope.path.to_owned(),
                line: call.func.span().start().line,
                symbol: self.scope.symbol.clone(),
                deferred_body: self.deferred_body,
            });
        }
        visit::visit_expr_call(self, call);
    }

    fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
        if call.method == "map_err"
            && let Some(mapper) = call.args.first()
        {
            let dropped = match mapper {
                Expr::Closure(closure) => closure
                    .inputs
                    .first()
                    .is_some_and(|pattern| self.ignores(pattern, None, &closure.body)),
                expr => expr_path(expr)
                    .and_then(|path| self.helpers.resolve(self.scope, path))
                    .is_some_and(|index| {
                        !self.helpers.receivers.contains(&index)
                            && self.helpers.discarded.contains(&(index, 0))
                    }),
            };
            if dropped {
                self.record("map-err", call.method.span(), &call.receiver, mapper);
            }
        }
        visit::visit_expr_method_call(self, call);
    }

    fn visit_expr_match(&mut self, expression: &'ast syn::ExprMatch) {
        for arm in &expression.arms {
            if !production(&arm.attrs) {
                continue;
            }
            if let Some(pattern) = error_pattern(&arm.pat)
                && self.ignores(
                    pattern,
                    arm.guard.as_ref().map(|(_, guard)| guard.as_ref()),
                    &arm.body,
                )
            {
                self.record("match-err", arm.pat.span(), &expression.expr, arm);
            }
            self.container.push(arm.pat.to_token_stream().to_string());
            self.visit_arm(arm);
            self.container.pop();
        }
        self.visit_expr(&expression.expr);
    }

    fn visit_expr_if(&mut self, expression: &'ast syn::ExprIf) {
        if let Expr::Let(condition) = expression.cond.as_ref()
            && let Some(pattern) = error_pattern(&condition.pat)
        {
            let mut usage = Uses::new(self.scope, self.helpers);
            usage.visit_block(&expression.then_branch);
            if discards(pattern, &usage.names) {
                let tag = &condition.pat;
                let branch = &expression.then_branch;
                self.record(
                    "if-err",
                    tag.span(),
                    &condition.expr,
                    &quote::quote!(#tag #branch),
                );
            }
        }
        visit::visit_expr_if(self, expression);
    }
}
