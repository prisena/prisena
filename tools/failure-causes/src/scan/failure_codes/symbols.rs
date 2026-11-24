use std::collections::{BTreeMap, BTreeSet};

use syn::{Expr, Item, Lit, Pat, Stmt, UseTree};

use super::super::{Body, Helpers, Source, expr_path, production, relative_key};
use super::profile::{ProductSelection, package_name};

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(super) enum Value {
    Text(String),
    Parameter(usize),
    Unknown,
}

pub(super) type Values = BTreeSet<Value>;
pub(super) type Bindings = BTreeMap<String, Values>;
pub(super) type LabelPair = (Values, Values);
pub(super) type PairBinding = ((String, String), Vec<LabelPair>);

#[derive(Default)]
pub(super) struct Scope {
    pub bindings: Bindings,
    pairs: BTreeMap<(String, String), Vec<LabelPair>>,
}

impl Scope {
    pub(super) fn bind(&mut self, bindings: Bindings) {
        self.pairs.retain(|(code, subject), _| {
            !bindings.contains_key(code) && !bindings.contains_key(subject)
        });
        self.bindings.extend(bindings);
    }

    pub(super) fn bind_pair(&mut self, pair: PairBinding) {
        self.pairs.insert(pair.0, pair.1);
    }
}

pub(super) fn unknown() -> Values {
    BTreeSet::from([Value::Unknown])
}

struct Constant<'ast> {
    module: Vec<String>,
    owner: Option<String>,
    expression: &'ast Expr,
}

struct Import {
    target: Vec<String>,
    default_product: bool,
}

#[derive(Default)]
pub(super) struct Definitions<'ast> {
    constants: BTreeMap<Vec<String>, Option<Constant<'ast>>>,
    imports: BTreeMap<Vec<String>, Option<Import>>,
    crate_roots: BTreeMap<String, Option<String>>,
    wire_codes: BTreeMap<String, BTreeMap<String, String>>,
}

impl<'ast> Definitions<'ast> {
    pub(super) fn new(sources: &'ast [Source], product: &ProductSelection) -> Self {
        let mut result = Self::default();
        for package in sources
            .iter()
            .map(|source| &source.module[0])
            .filter(|package| package.as_str() != "src-tauri")
            .collect::<BTreeSet<_>>()
        {
            result
                .crate_roots
                .entry(package_name(package).replace('-', "_"))
                .and_modify(|root| *root = None)
                .or_insert_with(|| Some(package.clone()));
        }
        for source in sources {
            let included = product.includes_attrs(&source.module[0], &source.attributes);
            result.collect(&source.module, &source.items, product, included);
        }
        result
    }

    /// Follow a named import from another scanned crate and its re-exports.
    /// A glob or ambiguous binding contributes no inferred call.
    pub(super) fn imported_helper(
        &self,
        helpers: &Helpers,
        body: &Body<'_>,
        path: &syn::Path,
    ) -> Option<(usize, bool)> {
        let local = relative_key(&body.module, body.owner.as_deref(), path)?;
        let mut import = self.imports.get(&local)?.as_ref()?;
        if import.target.first() == body.module.first() {
            return None;
        }
        let mut default_product = true;
        for _ in 0..16 {
            default_product &= import.default_product;
            if let Some(target) = helpers.by_name.get(&import.target) {
                return target.map(|target| (target, default_product));
            }
            import = self.imports.get(&import.target)?.as_ref()?;
        }
        None
    }

    fn collect_import(
        &mut self,
        module: &[String],
        prefix: &mut Vec<syn::Ident>,
        tree: &UseTree,
        default_product: bool,
    ) {
        let (name, local) = match tree {
            UseTree::Path(path) => {
                prefix.push(path.ident.clone());
                self.collect_import(module, prefix, &path.tree, default_product);
                prefix.pop();
                return;
            }
            UseTree::Group(group) => {
                for child in &group.items {
                    self.collect_import(module, prefix, child, default_product);
                }
                return;
            }
            UseTree::Name(name) if name.ident != "self" => (&name.ident, &name.ident),
            UseTree::Rename(rename) if rename.ident != "self" => (&rename.ident, &rename.rename),
            _ => return,
        };
        let target = if let Some(root) = prefix
            .first()
            .and_then(|part| self.crate_roots.get(&part.to_string()))
        {
            let Some(root) = root else { return };
            std::iter::once(root.clone())
                .chain(prefix[1..].iter().chain([name]).map(ToString::to_string))
                .collect()
        } else {
            let path = syn::Path {
                leading_colon: None,
                segments: prefix
                    .iter()
                    .chain([name])
                    .map(|ident| syn::PathSegment {
                        ident: ident.clone(),
                        arguments: syn::PathArguments::None,
                    })
                    .collect(),
            };
            let Some(target) = relative_key(module, None, &path) else {
                return;
            };
            target
        };
        let mut key = module.to_vec();
        key.push(local.to_string());
        self.imports
            .entry(key)
            .and_modify(|path| *path = None)
            .or_insert(Some(Import {
                target,
                default_product,
            }));
    }

    fn add_constant(
        &mut self,
        module: &[String],
        owner: Option<&syn::Ident>,
        name: &syn::Ident,
        expression: &'ast Expr,
    ) {
        let mut key = module.to_vec();
        key.extend(owner.map(ToString::to_string));
        key.push(name.to_string());
        self.constants
            .entry(key)
            .and_modify(|binding| *binding = None)
            .or_insert_with(|| {
                Some(Constant {
                    module: module.to_vec(),
                    owner: owner.map(ToString::to_string),
                    expression,
                })
            });
    }

    fn collect(
        &mut self,
        module: &[String],
        items: &'ast [Item],
        product: &ProductSelection,
        enclosing_product: bool,
    ) {
        for item in items {
            match item {
                Item::Use(item) if item.leading_colon.is_none() && production(&item.attrs) => {
                    let included =
                        enclosing_product && product.includes_attrs(&module[0], &item.attrs);
                    self.collect_import(module, &mut Vec::new(), &item.tree, included);
                }
                Item::Const(item) if production(&item.attrs) => {
                    self.add_constant(module, None, &item.ident, &item.expr);
                }
                Item::Enum(item)
                    if matches!(
                        item.ident.to_string().as_str(),
                        "SelectedHostErrorCode" | "StartupAdmissionDiagnosticCode"
                    ) && production(&item.attrs) =>
                {
                    let codes = self.wire_codes.entry(item.ident.to_string()).or_default();
                    for variant in &item.variants {
                        if production(&variant.attrs) {
                            let name = variant.ident.to_string();
                            let label =
                                serde_rename(&variant.attrs).unwrap_or_else(|| camel_case(&name));
                            codes.insert(name, label);
                        }
                    }
                }
                Item::Impl(item) if production(&item.attrs) && item.trait_.is_none() => {
                    let syn::Type::Path(owner) = item.self_ty.as_ref() else {
                        continue;
                    };
                    let Some(name) = owner.path.segments.last() else {
                        continue;
                    };
                    for member in &item.items {
                        if let syn::ImplItem::Const(item) = member
                            && production(&item.attrs)
                        {
                            self.add_constant(module, Some(&name.ident), &item.ident, &item.expr);
                        }
                    }
                }
                Item::Mod(child) if production(&child.attrs) => {
                    if let Some((_, items)) = &child.content {
                        let mut module = module.to_vec();
                        module.push(child.ident.to_string());
                        let included =
                            enclosing_product && product.includes_attrs(&module[0], &child.attrs);
                        self.collect(&module, items, product, included);
                    }
                }
                _ => {}
            }
        }
    }

    pub(super) fn wire_codes(&self, enum_name: &str) -> impl Iterator<Item = String> + '_ {
        self.wire_codes
            .get(enum_name)
            .into_iter()
            .flat_map(|values| values.values().cloned())
    }

    pub(super) fn wire_label(&self, path: &syn::Path) -> Option<String> {
        let mut segments = path.segments.iter().rev();
        let variant = segments.next()?.ident.to_string();
        let enum_name = segments.next()?.ident.to_string();
        self.wire_codes.get(&enum_name)?.get(&variant).cloned()
    }

    fn constant(
        &self,
        module: &[String],
        owner: Option<&str>,
        path: &syn::Path,
    ) -> Option<&Constant<'ast>> {
        let key = relative_key(module, owner, path)?;
        self.constants.get(&key)?.as_ref()
    }
}

fn camel_case(variant: &str) -> String {
    let mut code = variant.to_owned();
    if let Some(first) = code.get_mut(..1) {
        first.make_ascii_lowercase();
    }
    code
}

fn serde_rename(attributes: &[syn::Attribute]) -> Option<String> {
    attributes
        .iter()
        .filter(|attr| attr.path().is_ident("serde"))
        .find_map(|attr| {
            let fields = attr
                .parse_args_with(
                    syn::punctuated::Punctuated::<syn::Meta, syn::Token![,]>::parse_terminated,
                )
                .ok()?;
            fields.into_iter().find_map(|field| {
                let syn::Meta::NameValue(field) = field else {
                    return None;
                };
                let Expr::Lit(expr) = field.value else {
                    return None;
                };
                let Lit::Str(text) = expr.lit else {
                    return None;
                };
                field.path.is_ident("rename").then(|| text.value())
            })
        })
}

pub(super) struct Resolver<'a, 'ast> {
    pub definitions: &'a Definitions<'ast>,
    pub module: &'a [String],
    pub owner: Option<&'a str>,
    pub scopes: &'a [Scope],
    pub masked: Option<&'a Bindings>,
}

impl Resolver<'_, '_> {
    pub(super) fn resolve(&self, expression: &Expr) -> Values {
        self.value(expression, None, 16)
    }

    fn with_pattern<T>(&self, pattern: &Pat, resolve: impl FnOnce(&Resolver<'_, '_>) -> T) -> T {
        let mut masked = self.masked.cloned().unwrap_or_default();
        Self::assign(&mut masked, pattern, unknown());
        resolve(&Resolver {
            definitions: self.definitions,
            module: self.module,
            owner: self.owner,
            scopes: self.scopes,
            masked: Some(&masked),
        })
    }

    pub(super) fn paired(&self, code: &Expr, subject: &Expr) -> Option<Vec<LabelPair>> {
        let code = binding_name(code)?;
        let (subject, additional_subjects) = match subject {
            Expr::MethodCall(call) if call.method == "unwrap_or" && call.args.len() == 1 => {
                (&call.args[0], self.resolve(&call.receiver))
            }
            _ => (subject, Values::new()),
        };
        let subject = binding_name(subject)?;
        let scope = self.scopes.iter().rev().find(|scope| {
            scope.bindings.contains_key(&code) || scope.bindings.contains_key(&subject)
        })?;
        let mut pairs = scope.pairs.get(&(code, subject))?.clone();
        for (_, subjects) in &mut pairs {
            subjects.extend(additional_subjects.iter().cloned());
        }
        Some(pairs)
    }

    pub(super) fn pair_assignment(&self, pattern: &Pat, expression: &Expr) -> Option<PairBinding> {
        let Pat::Tuple(pattern) = pattern else {
            return None;
        };
        if pattern.elems.len() < 2 {
            return None;
        }
        let binding = |pattern: &Pat| match pattern {
            Pat::Ident(binding) if binding.mutability.is_none() && binding.subpat.is_none() => {
                Some(binding.ident.to_string())
            }
            _ => None,
        };
        let names = (binding(&pattern.elems[0])?, binding(&pattern.elems[1])?);
        let mut pairs = Vec::new();
        self.tuples(expression, &mut pairs);
        Some((names, pairs))
    }

    pub(super) fn binding(&self, name: &str) -> Option<&Values> {
        self.scopes
            .iter()
            .rev()
            .find_map(|scope| scope.bindings.get(name))
    }

    pub(super) fn rebind_subject(&self, pattern: &Pat, expression: &Expr) -> Vec<PairBinding> {
        let Pat::Ident(pattern) = pattern else {
            return Vec::new();
        };
        let Expr::MethodCall(call) = expression else {
            return Vec::new();
        };
        if pattern.mutability.is_some()
            || pattern.subpat.is_some()
            || call.method != "unwrap_or"
            || call.args.len() != 1
        {
            return Vec::new();
        }
        let subject = pattern.ident.to_string();
        if binding_name(&call.args[0]).as_deref() != Some(subject.as_str()) {
            return Vec::new();
        }
        let Some(scope) = self
            .scopes
            .iter()
            .rev()
            .find(|scope| scope.bindings.contains_key(&subject))
        else {
            return Vec::new();
        };
        let additional = self.resolve(&call.receiver);
        scope
            .pairs
            .iter()
            .filter_map(|(names, pairs)| {
                if names.1 != subject {
                    return None;
                }
                let mut pairs = pairs.clone();
                for (_, subjects) in &mut pairs {
                    subjects.extend(additional.iter().cloned());
                }
                Some((names.clone(), pairs))
            })
            .collect()
    }

    fn tuples(&self, expression: &Expr, pairs: &mut Vec<LabelPair>) {
        match expression {
            Expr::Tuple(tuple) if tuple.elems.len() >= 2 => {
                pairs.push((self.resolve(&tuple.elems[0]), self.resolve(&tuple.elems[1])));
            }
            Expr::Match(matched) => {
                for arm in &matched.arms {
                    if production(&arm.attrs) {
                        self.with_pattern(&arm.pat, |arm_scope| arm_scope.tuples(&arm.body, pairs));
                    }
                }
            }
            Expr::Paren(inner) => self.tuples(&inner.expr, pairs),
            Expr::Group(inner) => self.tuples(&inner.expr, pairs),
            Expr::Block(block) if matches!(block.block.stmts.as_slice(), [Stmt::Expr(_, None)]) => {
                if let Stmt::Expr(tail, None) = &block.block.stmts[0] {
                    self.tuples(tail, pairs);
                }
            }
            Expr::Return(_) | Expr::Break(_) | Expr::Continue(_) => {}
            _ => pairs.push((unknown(), unknown())),
        }
    }

    pub(super) fn assignments(&self, pattern: &Pat, expression: Option<&Expr>) -> Bindings {
        let mut result = BTreeMap::new();
        if let (Pat::Tuple(tuple), Some(expression)) = (pattern, expression) {
            for (index, element) in tuple.elems.iter().enumerate() {
                Self::assign(
                    &mut result,
                    element,
                    self.value(expression, Some(index), 16),
                );
            }
        } else {
            let values = expression.map_or_else(unknown, |expression| self.resolve(expression));
            Self::assign(&mut result, pattern, values);
        }
        result
    }

    fn assign(result: &mut Bindings, pattern: &Pat, values: Values) {
        match pattern {
            Pat::Ident(ident) => {
                let values = if ident.mutability.is_none() && ident.subpat.is_none() {
                    values
                } else {
                    unknown()
                };
                result.insert(ident.ident.to_string(), values);
                if let Some((_, nested)) = &ident.subpat {
                    Self::assign(result, nested, unknown());
                }
            }
            Pat::Type(typed) => Self::assign(result, &typed.pat, values),
            Pat::Paren(parenthesized) => Self::assign(result, &parenthesized.pat, values),
            Pat::TupleStruct(tuple)
                if tuple.elems.len() == 1
                    && tuple.path.segments.last().is_some_and(|part| {
                        matches!(part.ident.to_string().as_str(), "Some" | "Ok")
                    }) =>
            {
                Self::assign(result, &tuple.elems[0], values);
            }
            Pat::Tuple(tuple) => {
                for element in &tuple.elems {
                    Self::assign(result, element, unknown());
                }
            }
            Pat::TupleStruct(tuple) => {
                for element in &tuple.elems {
                    Self::assign(result, element, unknown());
                }
            }
            Pat::Struct(structure) => {
                for field in &structure.fields {
                    Self::assign(result, &field.pat, unknown());
                }
            }
            Pat::Reference(reference) => Self::assign(result, &reference.pat, unknown()),
            Pat::Or(or) => {
                for case in &or.cases {
                    Self::assign(result, case, unknown());
                }
            }
            Pat::Slice(slice) => {
                for element in &slice.elems {
                    Self::assign(result, element, unknown());
                }
            }
            _ => {}
        }
    }

    fn value(&self, expression: &Expr, member: Option<usize>, budget: usize) -> Values {
        let Some(budget) = budget.checked_sub(1) else {
            return unknown();
        };
        let next = |expr| self.value(expr, member, budget);
        match expression {
            Expr::Paren(expr) => next(&expr.expr),
            Expr::Group(expr) => next(&expr.expr),
            Expr::Reference(expr) => next(&expr.expr),
            Expr::Match(expr) => expr
                .arms
                .iter()
                .filter(|arm| production(&arm.attrs))
                .flat_map(|arm| {
                    self.with_pattern(&arm.pat, |arm_scope| {
                        arm_scope.value(&arm.body, member, budget)
                    })
                })
                .collect(),
            Expr::If(expr) => {
                let mut values = match expr.cond.as_ref() {
                    Expr::Let(condition) => self.with_pattern(&condition.pat, |scope| {
                        scope.tail(&expr.then_branch, member, budget)
                    }),
                    _ => self.tail(&expr.then_branch, member, budget),
                };
                if let Some((_, other)) = &expr.else_branch {
                    values.extend(next(other));
                }
                values
            }
            Expr::Block(expr) => self.tail(&expr.block, member, budget),
            Expr::Tuple(tuple) if member.is_some() => tuple
                .elems
                .get(member.unwrap())
                .map_or_else(unknown, |expr| self.value(expr, None, budget)),
            Expr::Call(call)
                if call.args.len() == 1 && expr_path(&call.func).is_some_and(wrapper) =>
            {
                next(&call.args[0])
            }
            Expr::MethodCall(call) if call.method == "unwrap_or" && call.args.len() == 1 => {
                let mut values = next(&call.receiver);
                values.extend(next(&call.args[0]));
                values
            }
            Expr::MethodCall(call)
                if call.args.is_empty()
                    && matches!(
                        call.method.to_string().as_str(),
                        "into" | "to_owned" | "to_string" | "as_str" | "clone"
                    ) =>
            {
                next(&call.receiver)
            }
            Expr::Lit(literal) if member.is_none() => match &literal.lit {
                Lit::Str(value) => BTreeSet::from([Value::Text(value.value())]),
                _ => unknown(),
            },
            Expr::Return(_) | Expr::Break(_) | Expr::Continue(_) => Values::new(),
            Expr::Path(path) if path.qself.is_none() => self.path(&path.path, member, budget),
            _ => unknown(),
        }
    }

    fn tail(&self, block: &syn::Block, member: Option<usize>, budget: usize) -> Values {
        match block.stmts.as_slice() {
            [Stmt::Expr(tail, None)] => self.value(tail, member, budget),
            _ => unknown(),
        }
    }

    fn path(&self, path: &syn::Path, member: Option<usize>, budget: usize) -> Values {
        if let Some(ident) = path.get_ident() {
            let name = ident.to_string();
            if self.masked.is_some_and(|masked| masked.contains_key(&name)) {
                return unknown();
            }
            if let Some(bound) = self
                .scopes
                .iter()
                .rev()
                .find_map(|scope| scope.bindings.get(&name))
            {
                return if member.is_none() {
                    bound.clone()
                } else {
                    unknown()
                };
            }
            if name == "None" {
                return Values::new();
            }
        }
        if member.is_none()
            && let Some(wire) = self.definitions.wire_label(path)
        {
            return Values::from([Value::Text(wire)]);
        }
        let Some(constant) = self.definitions.constant(self.module, self.owner, path) else {
            return unknown();
        };
        let resolver = Resolver {
            definitions: self.definitions,
            module: &constant.module,
            owner: constant.owner.as_deref(),
            scopes: &[],
            masked: None,
        };
        resolver.value(constant.expression, member, budget)
    }
}

fn wrapper(path: &syn::Path) -> bool {
    let mut parts = path.segments.iter().rev();
    match parts
        .next()
        .map(|segment| segment.ident.to_string())
        .as_deref()
    {
        Some("Some" | "Ok") => true,
        Some("from") => parts
            .next()
            .is_some_and(|segment| matches!(segment.ident.to_string().as_str(), "String" | "Cow")),
        _ => false,
    }
}

fn binding_name(expression: &Expr) -> Option<String> {
    match expression {
        Expr::Reference(reference) => binding_name(&reference.expr),
        Expr::MethodCall(call)
            if call.args.is_empty()
                && matches!(
                    call.method.to_string().as_str(),
                    "into" | "to_owned" | "as_str" | "clone"
                ) =>
        {
            binding_name(&call.receiver)
        }
        _ => expr_path(expression)?.get_ident().map(ToString::to_string),
    }
}
