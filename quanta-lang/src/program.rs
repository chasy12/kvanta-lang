use std::{collections::{HashMap, HashSet, LinkedList}, sync::Arc};

use quanta_parser::{ast::*, error::Error};
use BaseType::*;
use TypeName::*;
use crate::utils::text::{option_type, SETTERS};

/// Handlers the page calls with the pointer position in canvas units.
pub const MOUSE_HANDLERS: [&str; 5] = ["mouse", "mouseDrag", "mouseMove", "mouseDown", "mouseUp"];

#[derive(Debug, Clone)]
pub struct Scope {
    variables: HashMap<String, (Type, Expression)>,
    outer_scope: Box<Option<Scope>>,
}

#[cfg(test)]
mod diagnostic_tests {
    use super::*;
    fn errors(source: &str) -> Vec<Error> {
        let ast = quanta_parser::parse_ast(source).unwrap();
        let mut errors = create_program(ast).verify_all();
        errors.sort_by_key(|error| (error.start, error.finish));
        errors.dedup_by(|a, b| a.start == b.start && a.finish == b.finish && a.message == b.message);
        errors
    }
    #[test]
    fn visits_both_branches_and_later_functions() {
        let errors = errors("func one() {\n if (1) { int a = true; } else { int b = false; }\n}\nfunc main() {\n int c = true;\n}");
        assert_eq!(errors.len(), 4, "{:?}", errors);
    }
    #[test]
    fn checks_all_expression_siblings_and_print_arguments() {
        assert_eq!(errors("circle(missing, absent, 1);").len(), 2);
        assert_eq!(errors("int a = missing + absent;").len(), 2);
        assert_eq!(errors("print(missing);").len(), 1);
        assert_eq!(errors("circle(true, false, 1);").len(), 2);
    }
    #[test]
    fn retains_bad_initializers_declared_types() {
        let errors = errors("int a = true; int b = false; circle(a,b,2);");
        assert_eq!(errors.len(), 2, "{:?}", errors);
    }
    #[test]
    fn reports_duplicate_declarations_despite_invalid_initializers() {
        assert_eq!(errors("int a = 1; int a = missing; int b = true;").len(), 3);
    }
    #[test]
    fn reports_missing_return_despite_unrelated_body_errors() {
        assert_eq!(errors("func one() -> int { int a = true; } func main() {}").len(), 2);
    }
    #[test]
    fn strict_check_accepts_global_helpers_and_else_returns() {
        let ast = quanta_parser::parse_ast("global { int n = next(); } func next() -> int { return readInt(); } func main() { print(n); }").unwrap();
        assert!(create_program(ast).type_check().is_ok());
        let ast = quanta_parser::parse_ast("func main() -> int { if(true) { print(1); } else { return 2; } return 3; }").unwrap();
        assert!(create_program(ast).type_check().is_ok());
    }
    #[test]
    fn accepts_global_const_array_copies() {
        let source = "global { const int first=1; array<int,1> values={first}; } func main(){print(values);}";
        assert!(errors(source).is_empty());
        assert!(create_program(quanta_parser::parse_ast(source).unwrap()).type_check().is_ok());
    }

    #[test]
    fn infers_input_from_declared_types_in_both_checkers() {
        for source in [
            "int n=input(); float f=input(); bool b=input(); string s=input();",
            "float f=0.0; f=input(); array<string,2> a={input(),input()}; a[0]=input();",
            "global { string s=input(); } func next(float x)->float { return input(); } func main(){ float f=next(input()); }",
            "if(input()){ bool b=!input(); } while(input()){int n=input();} for i in(input()..input()){print(i);}",
            "float f=input()+input(); print(input()+1.5, 1+input(), input()<2.5, round(input()));",
            "array<array<float,2>,2> a={{input(),input()},{input(),input()}}; array<float,2> b={input()...};",
        ] {
            assert!(errors(source).is_empty(), "{}: {:?}", source, errors(source));
            assert!(create_program(quanta_parser::parse_ast(source).unwrap()).type_check().is_ok(), "{}", source);
        }
    }

    #[test]
    fn rejects_and_collects_ambiguous_input_calls() {
        let errors = errors("print(input(), input());");
        assert_eq!(errors.len(), 2, "{:?}", errors);
        assert!(errors.iter().all(|error| error.message == "Cannot infer input type; use input() in a typed expression"));
        assert_eq!(errors[0].start, (1, 7));
        assert!(create_program(quanta_parser::parse_ast("print(input());").unwrap()).type_check().is_err());
        assert_eq!(self::errors("input();").len(), 1);
    }

    #[test]
    fn rejects_unsupported_input_types() {
        for source in ["color c=input();", "array<int,2> a=input();"] {
            let errors = errors(source);
            assert_eq!(errors.len(), 1, "{}: {:?}", source, errors);
            assert!(errors[0].message.starts_with("input() does not support type"), "{}", source);
        }
    }

    #[test]
    fn input_inference_preserves_numeric_constraints_and_independent_errors() {
        assert!(errors("float f=input()+1;").is_empty());
        assert_eq!(errors("print(input()); int n=true;").len(), 2);
        assert_eq!(errors("if(input()<input()){} int n=true;").len(), 3);
        let arity_errors = errors("int n=input(1);");
        assert_eq!(arity_errors.len(), 1, "{:?}", arity_errors);
        assert!(arity_errors[0].message.contains("'input' expects 0 arguments"));
        assert_eq!(errors("if(true){float f=input();} float f=input();").len(), 0);
    }

    #[test]
    fn read_accepts_mutable_primitive_targets_in_both_checkers() {
        for source in [
            "int x=0; float y=0.0; bool z=false; read(x,y,z); read((x));",
            "string name=\"\"; read(name); array<int,2> a={0...}; int i=0; read(i,a[i]);",
            "array<array<float,2>,2> a={{0.0,0.0},{0.0,0.0}}; read(a[0][1]);",
            "global{int g=0;} func change(int v){read(v,g);} func main(){int n=0; read(n); change(n);}",
        ] {
            assert!(errors(source).is_empty(), "{}: {:?}", source, errors(source));
            assert!(create_program(quanta_parser::parse_ast(source).unwrap()).type_check().is_ok(), "{}", source);
        }
    }

    #[test]
    fn read_rejects_nonassignable_targets_and_collects_independent_errors() {
        let source = "const int c=0; int x=0; color colorValue=Color::Red; array<int,1> a={0}; read(c,1,x+1,missing,a,colorValue);";
        assert_eq!(errors(source).len(), 6, "{:?}", errors(source));
        for source in ["read();", "int read=0;", "int x=0; int y=read(x);", "string s=\"\"; int x=0; read(s,x);", "const array<int,1> a={0}; read(a[0]);", "array<int,1> a={0}; read(a[missing]);"] {
            assert!(!errors(source).is_empty(), "{}", source);
            assert!(create_program(quanta_parser::parse_ast(source).unwrap()).type_check().is_err(), "{}", source);
        }
    }

    #[test]
    fn read_rejects_elements_under_intermediate_const_arrays() {
        let source = "array<const array<int,2>,2> a={{0,0},{0,0}}; read(a[0][0]);";
        assert_eq!(errors(source).len(), 1);
        assert!(create_program(quanta_parser::parse_ast(source).unwrap()).type_check().is_err());
    }

    #[test]
    fn read_checks_indices_despite_invalid_roots() {
        assert_eq!(errors("const array<int,1> a={0}; read(a[missing]);").len(), 2);
        assert_eq!(errors("read(unknown[missing]);").len(), 2);
    }
}

impl Scope {
    fn get(&self, name: &str) -> Option<&(Type, Expression)> {
        if let Some(var) = self.variables.get(name) {
            return Some(var);
        }
        if let Some(outer) = self.outer_scope.as_ref() {
            return outer.get(name);
        }
        None
    }
}

#[derive(Debug, Clone)]
pub struct Program {
    pub lines: AstProgram, 
    pub scope : Scope,
    pub global_vars : HashMap<String, (Type, Expression)>,
    pub function_defs : HashMap<String, (Vec<(String, Type)>, Option<Type>)>,
    pub functions : HashMap<String, (Vec<(String, Type)>, Option<Type>, AstBlock)>,
    pub expanded_arrays : LinkedList<Expression>,
    loop_depth: usize,
    keywords: HashSet<String>
}

#[derive(Debug, Clone, PartialEq)]
pub enum ReturnType {
    None,
    Partial(Type),
    Full(Type),
}

impl ReturnType {
    pub fn t(&self) -> Option<&Type> {
        match self {
            ReturnType::None => None,
            ReturnType::Partial(t) => Some(t),
            ReturnType::Full(t) => Some(t),
        }
    }
}

fn int_type() -> Type 
{
    Type { type_name: Primitive(Int), is_const: false }
}

fn float_type() -> Type
{
    Type {type_name: Primitive(Float), is_const: false}
}

fn color_type() -> Type
{
    Type {type_name: Primitive(Color), is_const: false}
}

pub fn create_program(ast: AstProgram) -> Program {
    let mut program = Program {lines: ast, scope: Scope { variables: HashMap::new(), outer_scope: Box::new(None) },
    global_vars: HashMap::new(),
    expanded_arrays: LinkedList::new(),
    loop_depth: 0,
    functions: HashMap::new(), function_defs: HashMap::from([
        (String::from("circle"), (vec![
            (String::from("x"), int_type()),
            (String::from("y"), int_type()),
            (String::from("radius"), int_type())
        ], None)),
        (String::from("line"), (vec![
            (String::from("x1"), int_type()),
            (String::from("y1"), int_type()),
            (String::from("x2"), int_type()),
            (String::from("y2"), int_type())
        ], None)),
        (String::from("rectangle"), (vec![
            (String::from("x1"), int_type()),
            (String::from("y1"), int_type()),
            (String::from("x2"), int_type()),
            (String::from("y2"), int_type())
        ], None)),
        (String::from("setLineColor"), (vec![
            (String::from("color"), color_type())
        ], None)),
        (String::from("setFigureColor"), (vec![
            (String::from("color"), color_type())
        ], None)),
        (String::from("setLineWidth"), (vec![
            (String::from("width"), int_type())
        ], None)),
        (String::from("polygon"), (vec![], None)), // at least 6 Ints for polygon
        (String::from("arc"), (vec![
            (String::from("circle_x"), int_type()),
            (String::from("circle_y"), int_type()),
            (String::from("radius"), int_type()),
            (String::from("angle_from"), int_type()),
            (String::from("angle_to"), int_type())
        ], None)),
        (String::from("sleep"), (vec![
            (String::from("sleep_time"), int_type())
        ], None)),
        (String::from("animate"), (vec![], None)),
        (String::from("frame"), (vec![], None)),
        (String::from("setFps"), (vec![
            (String::from("fps"), int_type())
        ], None)),
        (String::from("clear"), (vec![], None)),
        (String::from("Color::Random"), (vec![], Some(color_type()))),
        (String::from("round"), (vec![
            (String::from("value"), float_type())
        ], Some(int_type()))),
        (String::from("decimal"), (vec![
            (String::from("value"), int_type())
        ], Some(float_type()))),
        (String::from("ceil"), (vec![
            (String::from("value"), float_type())
        ], Some(int_type()))),
        (String::from("floor"), (vec![
            (String::from("value"), float_type())
        ], Some(int_type()))),
        (String::from("abs"), (vec![
            (String::from("value"), int_type())
        ], Some(int_type()))),
        (String::from("sqrt"), (vec![
            (String::from("value"), float_type())
        ], Some(float_type()))),
        (String::from("random"), (vec![(String::from("lower_bound"), int_type()), (String::from("upper_bound"), int_type())], Some(int_type()))),
        (String::from("mouseX"), (vec![], Some(int_type()))),
        (String::from("mouseY"), (vec![], Some(int_type()))),
        (String::from("rgb"), (vec![
            (String::from("red"), int_type()),
            (String::from("green"), int_type()),
            (String::from("blue"), int_type())
        ], Some(color_type()))),
        (String::from("print"), (vec![], None)),
        (String::from("read"), (vec![], None)),
        (String::from("input"), (vec![], Some(int_type()))),
        (String::from("readInt"), (vec![], Some(int_type()))),
        (String::from("readFloat"), (vec![], Some(float_type()))),
        (String::from("readBool"), (vec![], Some(Type::typ(Bool)))),
        (String::from("readString"), (vec![], Some(Type::typ(StringType)))),
        (String::from("output"), (vec![], None)),
    ]), keywords: HashSet::from(["circle", "line", "rectangle", 
                    "setLineColor", "setFigureColor", "setLineWidth", "polygon", "arc", "sleep", "animate", "frame", "setFps", "clear", "rgb",
                    "round", "decimal", "ceil", "floor", "abs", "sqrt", "random", "mouseX", "mouseY", "print", "read", "input", "output", "readInt", "readFloat", "readBool", "readString",
                    "for", "while", "global", "func", "if", "else", "break", "continue", "len",
                    "int", "bool", "color", "float", "string", "array", "Color", "true", "false"
    ].map(|x| String::from(x)))};
    program.function_defs.insert("text".into(), (vec![
        ("x".into(), int_type()),
        ("y".into(), int_type()),
        ("content".into(), Type::typ(StringType)),
    ], None));
    program.keywords.insert("text".into());
    // string() accepts one value of any type; its arguments are checked separately.
    program.function_defs.insert("string".into(), (vec![], Some(Type::typ(StringType))));
    for (setter, option) in SETTERS {
        program.function_defs.insert(setter.into(), (vec![
            (option.into(), Type::typ(option_type(option).unwrap())),
        ], None));
        program.keywords.insert(setter.into());
    }
    program
}



impl Program {

    /// Resolve input types and inspect independent statements without executing
    /// the program. Failed declarations retain their declared type so
    /// the next use does not produce a misleading undefined-variable error.
    pub fn verify_all(&mut self) -> Vec<Error> {
        let mut errors = crate::input_inference::resolve(&mut self.lines, &self.function_defs);
        match self.lines.clone() {
            AstProgram::Block(block) => { self.verify_block(block, &mut errors); },
            AstProgram::Forest((functions, globals)) => {
                for function in &functions {
                    self.function_defs.insert(function.name.clone(), (function.args.clone(), function.return_type.clone()));
                }
                for (statement, coords) in globals {
                    if let AstStatement::Init { typ, val, expr } = statement {
                        let before = errors.len();
                        let verified = self.verify_expr(&expr, &mut errors).is_some();
                        let keyword = self.keywords.contains(&val);
                        let duplicate = self.contains_key(&val);
                        if keyword { errors.push(Error::type_er(format!("'{}' is a keyword, it cannot be the name of a variable", val), coords)); }
                        else if duplicate { errors.push(Error::logic(format!("Global variable {} is re-defined!", val), coords)); }
                        if verified && before == errors.len() {
                            if let Err(error) = self.type_check_init(typ.clone(), val.clone(), expr.clone(), coords) { errors.push(error); }
                        }
                        if !self.keywords.contains(&val) && !self.contains_key(&val) {
                            self.global_vars.insert(val, (typ, expr));
                        }
                    }
                }
                for function in functions {
                    self.verify_header(&function, &mut errors);
                    let mut sub = self.create_subprogram(None);
                    for (name, typ) in &function.args {
                        let placeholder = Expression { expr_type: ExpressionType::Value(BaseValue { val: BaseValueType::Int(0), coords: function.header }), coords: function.header };
                        sub.scope.variables.insert(name.clone(), (typ.clone(), placeholder));
                    }
                    let before = errors.len();
                    let returned = sub.verify_block(function.block.clone(), &mut errors);
                    // A missing return caused by an invalid return expression
                    // is dependent on its already reported error.
                    if before == errors.len() || returned.t().is_some() || !Self::contains_return(&function.block) {
                        match (&function.return_type, &returned) {
                            (Some(expected), ReturnType::Full(actual) | ReturnType::Partial(actual)) if expected != actual => errors.push(Error::logic(format!("Function {} return type mismatch: expected '{}', got '{}'", function.name, expected, actual), function.header)),
                            (Some(_), ReturnType::Partial(_)) => errors.push(Error::logic(format!("Expected a return statement at the end of function {}", function.name), function.header)),
                            (Some(expected), ReturnType::None) => errors.push(Error::logic(format!("Function {} has a return type '{}' defined but does not return anything", function.name, expected), function.header)),
                            (None, ReturnType::Full(actual)) => errors.push(Error::logic(format!("Function {} has no return type defined, but returns {}", function.name, actual), function.header)),
                            (None, ReturnType::Partial(_)) => errors.push(Error::logic(format!("Function {} has no return type defined", function.name), function.header)),
                            _ => {},
                        }
                    }
                }
            },
        }
        errors
    }

    fn verify_header(&self, function: &AstFunction, errors: &mut Vec<Error>) {
        if self.keywords.contains(&function.name) {
            errors.push(Error::type_er(format!("'{}' is a keyword, it cannot be the name of a function", function.name), function.header));
        }
        if self.global_vars.contains_key(&function.name) {
            errors.push(Error::type_er(format!("{} is a global variable, it cannot be the name of a function", function.name), function.header));
        }
        for (name, _) in &function.args {
            if self.keywords.contains(name) { errors.push(Error::type_er(format!("'{}' is a keyword, it cannot be the name of a variable", name), function.header)); }
            if self.global_vars.contains_key(name) { errors.push(Error::type_er(format!("{} is a global variable, it cannot be the name of a function argument", name), function.header)); }
        }
        if function.name == "keyboard" {
            if function.args.len() != 1 { errors.push(Error::type_er(format!("Special function 'keyboard' has to have exactly 1 argument"), function.header)); }
            else if function.args[0].1.type_name != Primitive(Int) { errors.push(Error::type_er(format!("Special function 'keyboard' has to receive an integer, but got {}", function.args[0].1), function.header)); }
        }
        if MOUSE_HANDLERS.contains(&function.name.as_str()) {
            let name = &function.name;
            if function.args.len() != 2 { errors.push(Error::type_er(format!("Special function '{}' has to have exactly 2 arguments", name), function.header)); }
            else if function.args.iter().any(|(_, typ)| typ.type_name != Primitive(Int)) { errors.push(Error::type_er(format!("Special function '{}' has to receive two integers, but got {} and {}", name, function.args[0].1, function.args[1].1), function.header)); }
        }
    }

    fn contains_return(block: &AstBlock) -> bool {
        block.nodes.iter().any(|node| match &node.statement {
            AstStatement::Return { .. } => true,
            AstStatement::If { block, else_block, .. } => Self::contains_return(block) || else_block.as_ref().is_some_and(Self::contains_return),
            AstStatement::For { block, .. } | AstStatement::ForEach { block, .. } | AstStatement::While { block, .. } => Self::contains_return(block),
            _ => false,
        })
    }

    fn verify_block(&mut self, block: AstBlock, errors: &mut Vec<Error>) -> ReturnType {
        let mut returned = ReturnType::None;
        for node in block.nodes {
            let coords = node.coords;
            let mut next_return = ReturnType::None;
            match node.statement {
                AstStatement::Command { name, args, named_args } => {
                    self.verify_call(&name, &args, node.coords, false, errors);
                    self.verify_named_args(&name, &named_args, errors);
                },
                AstStatement::Break | AstStatement::Continue => {
                    if self.loop_depth == 0 {
                        let keyword = if matches!(node.statement, AstStatement::Break) { "break" } else { "continue" };
                        errors.push(Error::logic(format!("{} can only be used inside a loop", keyword), node.coords));
                    }
                },
                AstStatement::Init { typ, val, expr } => {
                    let before = errors.len();
                    let verified = self.verify_expr(&expr, errors).is_some();
                    let keyword = self.keywords.contains(&val);
                    let duplicate = self.contains_key(&val);
                    if keyword { errors.push(Error::type_er(format!("'{}' is a keyword, it cannot be the name of a variable", val), node.coords)); }
                    else if duplicate { errors.push(Error::logic(format!("Variable {} is re-defined!", val), node.coords)); }
                    if verified && before == errors.len() {
                        if let Err(error) = self.type_check_init(typ.clone(), val.clone(), expr.clone(), node.coords) { errors.push(error); }
                    }
                    if !keyword && !duplicate {
                        self.scope.variables.insert(val, (typ, expr));
                    }
                },
                AstStatement::SetVal { val, expr } => {
                    let before = errors.len();
                    let verified = self.verify_expr(&expr, errors).is_some();
                    if let Err(error) = self.type_check_var(&val, node.coords) { errors.push(error); }
                    if verified && before == errors.len() {
                        if let Err(error) = self.type_check_set_val(val, expr, node.coords) { errors.push(error); }
                    }
                },
                AstStatement::If { clause, block, else_block } => {
                    if let Some(typ) = self.verify_expr(&clause, errors) {
                        if typ.type_name != Primitive(Bool) { errors.push(Error::logic(format!("If clause must be a bool expression"), clause.coords)); }
                    }
                    let mut sub = self.create_subprogram(Some(block.clone()));
                    let if_return = sub.verify_block(block, errors);
                    if let Some(other) = else_block {
                        let mut sub = self.create_subprogram(Some(other.clone()));
                        let else_return = sub.verify_block(other, errors);
                        if let (Some(a), Some(b)) = (if_return.t(), else_return.t()) {
                            if a != b { errors.push(Error::logic(format!("Return type of if and else block must match: '{}' != '{}'", a, b), node.coords)); }
                        }
                        next_return = if if_return == else_return { if_return } else { if_return.t().or(else_return.t()).cloned().map_or(ReturnType::None, ReturnType::Partial) };
                    } else { next_return = if_return.t().cloned().map_or(ReturnType::None, ReturnType::Partial); }
                },
                AstStatement::While { clause, block } => {
                    let before = errors.len();
                    if let Some(typ) = self.verify_expr(&clause, errors) {
                        if typ.type_name != Primitive(Bool) { errors.push(Error::logic(format!("While clause must be a bool expression"), clause.coords)); }
                    }
                    let mut sub = self.create_subprogram(Some(block.clone()));
                    sub.loop_depth += 1;
                    let body = sub.verify_block(block.clone(), errors);
                    next_return = self.verified_loop_flow(before, node.coords, body, errors, || {
                        self.type_check_while(clause, block).map(|(flow, _)| flow)
                    });
                },
                AstStatement::For { val, from, to, block } => {
                    let before = errors.len();
                    if let Err(error) = self.check_loop_variable(&val, node.coords) { errors.push(error); }
                    for expr in [&from, &to] {
                        if let Some(typ) = self.verify_expr(expr, errors) {
                            if typ.type_name != Primitive(Int) { errors.push(Error::logic(format!("For loop range can only be integer values"), expr.coords)); }
                        }
                    }
                    let mut sub = self.create_subprogram(Some(block.clone()));
                    sub.loop_depth += 1;
                    sub.scope.variables.entry(val.clone()).or_insert((Type::typ(Int), from.clone()));
                    let body = sub.verify_block(block.clone(), errors);
                    next_return = self.verified_loop_flow(before, node.coords, body, errors, || {
                        self.type_check_for(val, from, to, block, coords).map(|(flow, _)| flow)
                    });
                },
                AstStatement::ForEach { val, iterable, block } => {
                    let before = errors.len();
                    if let Err(error) = self.check_loop_variable(&val, node.coords) { errors.push(error); }
                    let element = match self.verify_expr(&iterable, errors) {
                        Some(Type { type_name: Array(inner, _), .. }) => Self::mutable_copy_type(inner.as_ref().clone().unwrap_or(Type::typ(Int))),
                        Some(_) => { errors.push(Error::type_er(String::from("For loop elements must come from an array"), iterable.coords)); Type::typ(Int) },
                        None => Type::typ(Int),
                    };
                    let mut sub = self.create_subprogram(Some(block.clone()));
                    sub.loop_depth += 1;
                    sub.scope.variables.entry(val.clone()).or_insert((element, iterable.clone()));
                    let body = sub.verify_block(block.clone(), errors);
                    next_return = self.verified_loop_flow(before, node.coords, body, errors, || {
                        self.type_check_foreach(&val, &iterable, block, coords).map(|(flow, _)| flow)
                    });
                },
                AstStatement::Return { expr } => {
                    if let Some(typ) = self.verify_expr(&expr, errors) { next_return = ReturnType::Full(typ); }
                },
            }
            if let Some(next) = next_return.t() {
                if let Some(previous) = returned.t() {
                    if previous != next { errors.push(Error::logic(format!("Return type mismatch: expected '{}', got '{}'", previous, next), node.coords)); }
                }
                if !matches!(returned, ReturnType::Full(_)) { returned = next_return; }
            }
        }
        returned
    }

    fn verified_loop_flow<F: FnOnce() -> Result<ReturnType, Error>>(&self, before: usize, coords: Coords, body: ReturnType, errors: &mut Vec<Error>, checked: F) -> ReturnType {
        let (row, col, end_row, end_col) = coords;
        if errors.len() == before && !errors.iter().any(|error| error.start >= (row,col) && error.finish <= (end_row,end_col)) {
            match checked() {
                Ok(flow) => return flow,
                Err(error) => errors.push(error),
            }
        }
        body.t().cloned().map_or(ReturnType::None, ReturnType::Partial)
    }

    fn verify_named_args(&self, name: &str, args: &[(String, Expression)], errors: &mut Vec<Error>) {
        let mut seen = HashSet::new();
        for (option, expr) in args {
            let actual = self.verify_expr(expr, errors);
            if name != "text" {
                errors.push(Error::type_er(String::from("Named arguments are only supported by text()"), expr.coords));
                continue;
            }
            if !seen.insert(option) { errors.push(Error::logic(format!("Duplicate text option '{}'", option), expr.coords)); }
            let Some(expected) = option_type(option) else {
                errors.push(Error::type_er(format!("Unknown text option '{}'", option), expr.coords));
                continue;
            };
            if let Some(actual) = actual {
                if actual.type_name != Primitive(expected.clone()) {
                    errors.push(Error::type_er(format!("Text option '{}' expects '{}', got '{}'", option, expected.to_string(), actual), expr.coords));
                }
            }
        }
    }

    fn verify_call(&self, name: &str, args: &[Expression], coords: Coords, value: bool, errors: &mut Vec<Error>) {
        if name == "read" {
            if value { errors.push(Error::type_er(format!("Function {} has no return type", name), coords)); }
            else { self.verify_read(args, coords, errors); }
            return;
        }
        let types: Vec<_> = args.iter().map(|arg| self.verify_expr(arg, errors)).collect();
        if name == "abs" {
            if args.len() != 1 {
                errors.push(Error::type_er(format!("Function 'abs' expects 1 argument, but got {}", args.len()), coords));
            }
            for typ in types.iter().flatten() {
                if !matches!(typ.type_name, Primitive(Int | Float)) {
                    errors.push(Error::type_er(format!("Function 'abs' expects argument 'value' of type 'int' or 'float', but got '{}'", typ), coords));
                }
            }
            return;
        }
        if name == "len" || name == "string" {
            if args.len() != 1 {
                errors.push(Error::type_er(format!("{} expects 1 argument, got {}", name, args.len()), coords));
            }
            for (arg, typ) in args.iter().zip(&types) {
                if let Some(typ) = typ {
                    if name == "len" && !matches!(typ.type_name, Array(_, _)) {
                        errors.push(Error::type_er(String::from("len expects an array argument"), arg.coords));
                    } else if name == "string" {
                        if let Err(error) = Self::check_display_type(typ, arg.coords) { errors.push(error); }
                    }
                }
            }
            return;
        }
        let Some((params, return_type)) = self.function_defs.get(name) else {
            errors.push(if value { Error::type_er(format!("Unknown function '{}'", name), coords) } else { Error::logic(format!("Unknown command: {}", name), coords) });
            return;
        };
        if value && return_type.is_none() {
            errors.push(Error::type_er(format!("Function {} has no return type", name), coords));
        }
        if name == "print" || name == "output" {
            if name == "print" {
                for (arg, typ) in args.iter().zip(&types) {
                    if let Some(typ) = typ { if let Err(error) = Self::check_display_type(typ, arg.coords) { errors.push(error); } }
                }
            }
            return;
        }
        if name == "polygon" {
            if args.len() < 6 || args.len() % 2 != 0 { errors.push(Error::logic(format!("Wrong number of arguments for command polygon: got {}, expected at least 6 (even number) for polygon", args.len()), coords)); }
            for (arg, typ) in args.iter().zip(types) {
                if let Some(typ) = typ { if typ.type_name != Primitive(Int) { errors.push(Error::type_er(format!("Wrong type of argument for command {}: got '{}', expected Int", name, typ), arg.coords)); } }
            }
            return;
        }
        if params.len() != args.len() {
            errors.push(if value { Error::type_er(format!("Funcion '{}' expects {} arguments, but got {}", name, params.len(), args.len()), coords) } else { Error::logic(format!("Wrong number of arguments for command '{}': got {}, expected {}", name, args.len(), params.len()), coords) });
        }
        for (((param_name, param_type), arg), typ) in params.iter().zip(args).zip(types) {
            if let Some(typ) = typ {
                if name == "text" && param_name == "content" {
                    if let Err(error) = Self::check_display_type(&typ, arg.coords) { errors.push(error); }
                    continue;
                }
                let compatible = if value { param_type.can_assign(&typ) } else { param_type.type_name == typ.type_name };
                if !compatible {
                    errors.push(if value { Error::type_er(format!("Funcion '{}' expects argument '{}' of type '{}', but got '{}'", name, param_name, param_type, typ), arg.coords) } else { Error::type_er(format!("Wrong type of argument '{}' for command '{}': got '{}', expected '{}'", param_name, name, typ, param_type), arg.coords) });
                }
            }
        }
    }

    fn verify_read(&self, args: &[Expression], coords: Coords, errors: &mut Vec<Error>) {
        if args.is_empty() {
            errors.push(Error::type_er(String::from("read() requires at least one target"), coords));
        }
        for arg in args {
            let Some(variable) = crate::read_targets::target(arg) else {
                errors.push(Error::type_er(String::from("read() targets must be variables or array elements"), arg.coords));
                continue;
            };
            // Index expressions are independent of whether the target root
            // exists, is mutable or has a supported element type.
            if let VariableCall::ArrayCall(_, indices) = variable {
                for index in indices {
                    let index = index.clone().to_expr();
                    if let Some(typ) = self.verify_expr(&index, errors) {
                        if typ.type_name != Primitive(Int) {
                            errors.push(Error::type_er(String::from("Array indices must be integers"), index.coords));
                        }
                    }
                }
            }
            let typ = match self.type_check_var_shape(variable, arg.coords) {
                Ok(typ) => typ,
                Err(error) => { errors.push(error); continue; }
            };
            if self.read_target_is_const(variable) {
                errors.push(Error::type_er(format!("Const variable {} cannot be reassigned", variable), arg.coords));
                continue;
            }
            if !matches!(typ.type_name, Primitive(Int | Float | Bool | StringType)) {
                errors.push(Error::type_er(format!("read() does not support target type {}", typ), arg.coords));
                continue;
            }
            if args.len() > 1 && typ.type_name == Primitive(StringType) {
                errors.push(Error::type_er(String::from("Read string targets separately"), arg.coords));
            }
        }
    }

    fn read_target_is_const(&self, variable: &VariableCall) -> bool {
        let (name, depth) = match variable {
            VariableCall::Name(name) => (name, 0),
            VariableCall::ArrayCall(name, indices) => (name, indices.len()),
        };
        let Some((root, _)) = self.get(name) else { return false; };
        let mut typ = root;
        for step in 0..=depth {
            if typ.is_const { return true; }
            if step == depth { break; }
            match &typ.type_name {
                Array(inner, _) => {
                    if let Some(inner) = inner.as_ref() { typ = inner; }
                    else { break; }
                }
                _ => break,
            }
        }
        false
    }

    fn verify_expr(&self, expr: &Expression, errors: &mut Vec<Error>) -> Option<Type> {
        let before = errors.len();
        match &expr.expr_type {
            ExpressionType::Value(value) => { self.verify_value(value, errors); },
            ExpressionType::Unary(_, inner) => { self.verify_expr(inner, errors); },
            ExpressionType::Binary(op, lhs, rhs) => {
                let left = self.verify_expr(lhs, errors);
                let right = self.verify_expr(rhs, errors);
                let string = [left.as_ref(), right.as_ref()].iter().any(|typ| typ.is_some_and(|typ| typ.type_name == Primitive(StringType)));
                if !string {
                    for (operand, typ) in [(lhs.as_ref(), left), (rhs.as_ref(), right)] {
                        if let Some(typ) = typ {
                            if *op == Operator::AND || *op == Operator::OR {
                                if typ.type_name != Primitive(Bool) { errors.push(Error::type_er(format!("Expected bool expression for operator '{:?}', got '{}'", *op, typ), operand.coords)); }
                            } else if typ.type_name != Primitive(Int) && typ.type_name != Primitive(Float) {
                                errors.push(Error::type_er(format!("Expected int or float expression for operator '{:?}', got '{}'", *op, typ), operand.coords));
                            }
                        }
                    }
                }
            },
        }
        // The inference pass may already have diagnosed an input within this
        // expression. Visit its siblings, then suppress dependent type errors.
        let (row, col, end_row, end_col) = expr.coords;
        if errors.len() != before || errors.iter().any(|error|
            error.start >= (row, col) && error.finish <= (end_row, end_col)) { return None; }
        match self.type_check_expr(expr) {
            Ok(typ) => Some(typ),
            Err(error) => { errors.push(error); None },
        }
    }

    fn verify_value(&self, value: &BaseValue, errors: &mut Vec<Error>) {
        match &value.val {
            BaseValueType::Array(values) => { for value in values { self.verify_value(value, errors); } },
            BaseValueType::ExpandingArray(value) => self.verify_value(value, errors),
            BaseValueType::FunctionCall(name, args, _) => self.verify_call(name, args, value.coords, true, errors),
            _ => { if let Err(error) = self.type_check_baseval(value) { errors.push(error); } },
        }
    }

    fn get(&self, name: &str) -> Option<&(Type, Expression)> {
        if let Some(var) = self.scope.get(name){
            return Some(var);
        }
        self.global_vars.get(name)
    }

    fn contains_key(&self, name: &str) -> bool {
        if self.scope.get(name).is_some() {
            return true;
        }
        self.global_vars.contains_key(name)
    }

    fn create_subprogram(&self, lines: Option<AstBlock>) -> Program {
        Program {
            lines: lines.map(|x| AstProgram::Block(x)).unwrap_or(self.lines.clone()),
            scope: Scope { variables: HashMap::new(), outer_scope: Box::new(Some(self.scope.clone())) },
            global_vars: self.global_vars.clone(),
            functions: self.functions.clone(),
            function_defs: self.function_defs.clone(),
            expanded_arrays: self.expanded_arrays.clone(),
            loop_depth: self.loop_depth,
            keywords: self.keywords.clone()
        }
    }

    pub fn type_check(&mut self) -> Result<ReturnType, Error> {
        if let Some(error) = crate::input_inference::resolve(&mut self.lines, &self.function_defs).into_iter().next() {
            return Err(error);
        }
        match self.lines {
            AstProgram::Block(ref block) => {
                Self::validate_loop_control(block, self.loop_depth)?;
                let (return_type, new_block) = self.type_check_block(block.clone())?;
                self.lines = quanta_parser::ast::AstProgram::Block(new_block);
                return Ok(return_type);
            }
            AstProgram::Forest(ref forest) => {
                // Globals may call helpers declared anywhere in the forest.
                // Validate the headers after global names are registered.
                for function in &forest.0 {
                    self.function_defs.insert(function.name.clone(), (function.args.clone(), function.return_type.clone()));
                }
                for (astst, (coords)) in &forest.1 {
                    if let AstStatement::Init{typ, val, expr} = astst {
                        let name = val;
                        if self.keywords.contains(name) {
                            return Err(Error::type_er(format!("'{}' is a keyword, it cannot be the name of a variable", name), *coords));
                        }
                        let (expr_type, new_expr) = self.clone().type_check_init(typ.clone(), name.clone(), expr.clone(), coords.clone())?;
                        if expr_type.type_name != typ.type_name {
                            return Err(Error::type_er(format!("Global variable {} of type {} cannot be assigned a type {}", name, typ.to_string(), expr_type.to_string()), *coords));
                        }
                        if self.contains_key(name) {
                            return Err(Error::logic(format!("Global variable {} is re-defined!", name), *coords));
                        }
                        self.global_vars.insert(name.clone(), (expr_type, new_expr));
                    }
                }

                for func in &forest.0 {
                    if self.keywords.contains(&func.name) {
                        return Err(Error::type_er(format!("'{}' is a keyword, it cannot be the name of a function", func.name), func.header));
                    }
                    if self.global_vars.contains_key(&func.name) {
                        return Err(Error::type_er(format!("{} is a global variable, it cannot be the name of a function", func.name), func.header))
                    }
                    for (argname, _) in &func.args {
                        if self.keywords.contains(argname) { 
                            return Err(Error::type_er(format!("'{}' is a keyword, it cannot be the name of a variable", argname), func.header));
                        }
                        if self.global_vars.contains_key(argname) {
                            return Err(Error::type_er(format!("{} is a global variable, it cannot be the name of a function argument", argname), func.header))
                        }
                    }
                    if &func.name == "keyboard" {
                        if func.args.len() != 1 {
                            return Err(Error::type_er(format!("Special function 'keyboard' has to have exactly 1 argument"), func.header));
                        }
                        if func.args.get(0).unwrap().clone().1.type_name != TypeName::Primitive(BaseType::Int) {
                            return Err(Error::type_er(format!("Special function 'keyboard' has to receive an integer, but got {}", func.args.get(0).unwrap().clone().1.to_string()), func.header));
                        }
                    }
                    if MOUSE_HANDLERS.contains(&func.name.as_str()) {
                        if func.args.len() != 2 {
                            return Err(Error::type_er(format!("Special function '{}' has to have exactly 2 arguments", func.name), func.header));
                        }
                        if func.args.get(0).unwrap().clone().1.type_name != TypeName::Primitive(BaseType::Int)
                         || func.args.get(1).unwrap().clone().1.type_name != TypeName::Primitive(BaseType::Int) {
                            return Err(Error::type_er(format!("Special function '{}' has to receive two integers, but got {} and {}", func.name, func.args.get(0).unwrap().clone().1.to_string(), func.args.get(1).unwrap().clone().1.to_string()), func.header));
                        }
                    }
                    self.function_defs.insert(func.name.clone(), (func.args.clone(), func.return_type.clone()));
                }
                
                for func in &forest.0 {
                    let mut sub = self.create_subprogram(None);
                    for arg in &func.args {
                        let simple_expr = {
                            match arg.1.type_name.clone() {
                                Primitive(Int) => Expression{expr_type: ExpressionType::Value(BaseValue{val: BaseValueType::Int(0), coords: (0,0,0,0)}), coords: (0,0,0,0)},
                                Primitive(Float) => Expression{expr_type: ExpressionType::Value(BaseValue{val: BaseValueType::Float(0.0), coords: (0,0,0,0)}), coords: (0,0,0,0)},
                                Primitive(Bool) => Expression{expr_type: ExpressionType::Value(BaseValue{val: BaseValueType::Bool(false), coords: (0,0,0,0)}), coords: (0,0,0,0)},
                                Primitive(Color) => Expression{expr_type: ExpressionType::Value(BaseValue{val: BaseValueType::Color(0,0,0,255), coords: (0,0,0,0)}), coords: (0,0,0,0)},
                                Primitive(StringType) => Expression { expr_type: ExpressionType::Value(BaseValue{val: BaseValueType::StringVal("".to_string()), coords: (0,0,0,0)}), coords: (0,0,0,0) },
                                Array(_, _) => {
                                    Expression{expr_type: ExpressionType::Value(BaseValue{val: BaseValueType::Array(vec![]), coords: (0,0,0,0)}), coords: (0,0,0,0)}
                                },
                                ExpandingArray(_, _) => todo!(),}
                        };
                        sub.scope.variables.insert(arg.0.clone(), (arg.1.clone(), simple_expr));
                    }
                    let new_block = sub.type_check_function(func.clone())?;
                    if let AstProgram::Block(ast) = new_block {
                        println!("Got new astblock: {:?}", ast);
                        self.functions.insert(func.name.clone(), (func.args.clone(), func.return_type.clone(), ast));
                    }
                }
                Ok(ReturnType::None)
            }
        }
    }

    pub fn type_check_function(&mut self, func: AstFunction) -> Result<AstProgram, Error> {
        let mut func_prog = self.create_subprogram(Some(func.block));
        func_prog.loop_depth = 0;
        match func_prog.type_check() {
            Ok(ReturnType::Full(t)) => {
                if let Some(return_type) = &func.return_type {
                    if t != *return_type {
                        Err(Error::logic(format!("Function {} return type mismatch: expected '{}', got '{}'", func.name, return_type, t), func.header))
                    } else {
                        Ok(func_prog.lines)
                    }
                } else {
                    Err(Error::logic(format!("Function {} has no return type defined, but returns {}", func.name, t), func.header))
                }
            },
            Ok(ReturnType::Partial(t)) => {
                if let Some(return_type) = &func.return_type {
                    if t != *return_type {
                        return Err(Error::logic(format!("Function {} return type mismatch: expected '{}', got '{}'", func.name, return_type, t), func.header));
                    }
                    return Err(Error::logic(format!("Expected a return statement at the end of function {}", func.name), func.header));
                } else {
                    return Err(Error::logic(format!("Function {} has no return type defined", func.name), func.header));
                }
            },
            Ok(ReturnType::None) => {
                if let Some(rt) = func.return_type {
                    return Err(Error::logic(format!("Function {} has a return type '{}' defined but does not return anything", func.name, rt), func.header));
                }
                Ok(func_prog.lines)
            },
            Err(err) => return Err(err),   
        }
    }

    fn validate_loop_control(block: &AstBlock, depth: usize) -> Result<(), Error> {
        for node in &block.nodes {
            match &node.statement {
                AstStatement::Break | AstStatement::Continue if depth == 0 => {
                    let keyword = if matches!(node.statement, AstStatement::Break) { "break" } else { "continue" };
                    return Err(Error::logic(format!("{} can only be used inside a loop", keyword), node.coords));
                },
                AstStatement::If { block, else_block, .. } => {
                    Self::validate_loop_control(block, depth)?;
                    if let Some(block) = else_block { Self::validate_loop_control(block, depth)?; }
                },
                AstStatement::For { block, .. } | AstStatement::ForEach { block, .. } | AstStatement::While { block, .. } => {
                    Self::validate_loop_control(block, depth + 1)?;
                },
                _ => {},
            }
        }
        Ok(())
    }

    pub fn type_check_block(&mut self, block: AstBlock) -> Result<(ReturnType, AstBlock), Error> {
        let mut return_type: Option<Type> = None;
        let mut new_block = AstBlock { nodes: vec![], coords: block.coords };
        for line in block.nodes {
            let (statement, flow) = match &line.statement {
                AstStatement::Command { name, args, named_args } => {
                    if let Some(err) = self.clone().type_check_command(name.clone(), args.clone(), line.coords) {
                        return Err(err);
                    }
                    let mut seen = HashSet::new();
                    for (option, expr) in named_args {
                        if name != "text" {
                            return Err(Error::type_er("Named arguments are only supported by text()".into(), expr.coords));
                        }
                        let expected = option_type(option).ok_or_else(||
                            Error::type_er(format!("Unknown text option '{}'", option), expr.coords))?;
                        if !seen.insert(option) {
                            return Err(Error::logic(format!("Duplicate text option '{}'", option), expr.coords));
                        }
                        let actual = self.type_check_expr(expr)?;
                        if actual.type_name != Primitive(expected.clone()) {
                            return Err(Error::type_er(format!("Text option '{}' expects '{}', got '{}'", option, expected.to_string(), actual), expr.coords));
                        }
                    }
                    (line.statement.clone(), ReturnType::None)
                },
                AstStatement::Init { typ, val, expr } => {
                    let (typ, expr) = self.type_check_init(typ.clone(), val.clone(), expr.clone(), line.coords)?;
                    self.scope.variables.insert(val.clone(), (typ.clone(), expr.clone()));
                    (AstStatement::Init { typ, val: val.clone(), expr }, ReturnType::None)
                },
                AstStatement::SetVal { val, expr } => {
                    self.type_check_set_val(val.clone(), expr.clone(), line.coords)?;
                    // Assignment does not change the declared type or create a new binding.
                    (line.statement.clone(), ReturnType::None)
                },
                AstStatement::If { clause, block, else_block } => {
                    let (flow, block, else_block) = self.type_check_if(clause.clone(), block.clone(), else_block.clone())?;
                    (AstStatement::If { clause: clause.clone(), block, else_block }, flow)
                },
                AstStatement::For { val, from, to, block } => {
                    let (flow, block) = self.type_check_for(val.clone(), from.clone(), to.clone(), block.clone(), line.coords)?;
                    (AstStatement::For { val: val.clone(), from: from.clone(), to: to.clone(), block }, flow)
                },
                AstStatement::ForEach { val, iterable, block } => {
                    let (flow, block) = self.type_check_foreach(val, iterable, block.clone(), line.coords)?;
                    (AstStatement::ForEach { val: val.clone(), iterable: iterable.clone(), block }, flow)
                },
                AstStatement::While { clause, block } => {
                    let (flow, block) = self.type_check_while(clause.clone(), block.clone())?;
                    (AstStatement::While { clause: clause.clone(), block }, flow)
                },
                AstStatement::Break | AstStatement::Continue => {
                    if self.loop_depth == 0 {
                        let keyword = if matches!(line.statement, AstStatement::Break) { "break" } else { "continue" };
                        return Err(Error::logic(format!("{} can only be used inside a loop", keyword), line.coords));
                    }
                    (line.statement.clone(), ReturnType::None)
                },
                AstStatement::Return { expr } => {
                    (line.statement.clone(), ReturnType::Full(self.type_check_expr(expr)?))
                },
            };
            if let Some(t) = flow.t() {
                if let Some(previous) = &return_type {
                    if previous != t {
                        return Err(Error::logic(format!("Return type mismatch: expected '{}', got '{}'", previous, t), line.coords));
                    }
                }
                return_type = Some(t.clone());
            }
            new_block.nodes.push(AstNode { statement, coords: line.coords });
            if let ReturnType::Full(t) = flow {
                return Ok((ReturnType::Full(t), new_block));
            }
        }
        Ok((return_type.map(ReturnType::Partial).unwrap_or(ReturnType::None), new_block))
    }

    fn type_check_command(&self, name : String, args : Vec<Expression>, coords: Coords) -> Option<Error> {
        if name == "len" {
            return self.type_check_length(&args, coords).err();
        }
        if name == "string" {
            return self.type_check_string_conversion(&args, coords).err();
        }
        if name == "read" {
            let mut errors = vec![];
            self.verify_read(&args, coords, &mut errors);
            return errors.into_iter().next();
        }
        // todo warning unused return type
        if let Some((params, _)) = self.function_defs.get(&name) {
            if name == "polygon" {
                if args.len() < 6 || args.len() % 2 != 0 {
                    return Some(Error::logic(format!("Wrong number of arguments for command polygon: got {}, expected at least 6 (even number) for polygon", args.len()), coords));
                }
                for arg in &args {
                    match self.clone().type_check_expr(arg) {
                        Err(error) => return Some(error),
                        Ok(arg_type) => {
                            if arg_type.type_name != Primitive(Int) {
                                return Some(Error::type_er(format!("Wrong type of argument for command {}: got '{}', expected Int", name, arg_type), coords));
                            }
                        }
                    }
                }
                return None;
            }
            if name == "print" {
                return args.iter().find_map(|arg| self.type_check_expr(arg)
                    .and_then(|typ| Self::check_display_type(&typ, arg.coords)).err());
            }
            if name == "output" {
                return None;
            }
            if name == "abs" {
                return self.type_check_abs(&args, coords).err();
            }
            if params.len() != args.len() {
                return Some(Error::logic(format!("Wrong number of arguments for command '{}': got {}, expected {}", name, args.len(), params.len()), coords));
            }
            for (i, (param_name,param_type)) in params.iter().enumerate() {
                match self.clone().type_check_expr(&args[i]) {
                    Err(error) => return Some(error),
                    Ok(arg_type) => {
                        // Formatting content accepts any checked value; coordinates stay ints.
                        if name == "text" && i == 2 {
                            if let Err(error) = Self::check_display_type(&arg_type, args[i].coords) {
                                return Some(error);
                            }
                            continue;
                        }
                        if arg_type.type_name != param_type.type_name {
                            return Some(Error::type_er(format!("Wrong type of argument '{}' for command '{}': got '{}', expected '{}'", param_name, name, arg_type, param_type), coords));
                        }
                    }
                }
                
            }
        } else {
            return Some(Error::logic(format!("Unknown command: {}", name), coords));
        }
        None
    }

    fn type_check_set_val(&self, val: VariableCall, expr: Expression, coords: Coords) -> Result<(Type, Expression), Error> {
        let var_type = self.clone().type_check_var(&val, coords)?;
        if var_type.is_const {
            return Err(Error::type_er(format!("Const variable {} cannot be reassigned", val), coords));
        }
        let expr_type = self.clone().type_check_expr(&expr)?;
        if !var_type.can_assign(&expr_type) {
            return Err(Error::logic(format!("Cannot assign expression of type '{}' to variable '{}' of type '{}'!", expr_type, val, var_type), coords));
        }
        Ok((var_type, expr))
    }

    fn fill_array_recursive(&self, array_type : &Type, val: BaseValue) -> BaseValue {
        match &array_type.type_name {
            Primitive(base_type) => val,
            Array(inner_type, size) => {
                let inner_value = self.fill_array_recursive(&inner_type.clone().unwrap(), val);
                let result = std::iter::repeat_n(inner_value, *size).collect();
                BaseValue{ val: BaseValueType::Array(result), coords: (0,0,0,0) }
            }
            ExpandingArray(_,_) => {
                panic!("Variable type cannot be an array literal!");
            }
        }
    } 

    fn type_check_init(&mut self, new_type_def : Type, val : String, expr : Expression, coords: Coords) -> Result<(Type, Expression), Error>{
        if self.keywords.contains(&val) {
            return Err(Error::type_er(format!("'{}' cannot be a variable, it is a keyword", val), coords));
        }
        if let Some(_) = self.get(&val) {
            return Err(Error::logic(format!("Variable {} is re-defined!", val), coords));
        } else {
            let expr_type = self.clone().type_check_expr(&expr)?;
            if !new_type_def.can_assign(&expr_type) {
                return Err(Error::logic(format!("Cannot assign expression of type '{}' to variable '{}' of type '{}'!", expr_type, val, new_type_def), coords));
            }
            if let ExpandingArray(_, inner_val) = expr_type.type_name {
                if let TypeName::Array(_, _) = &new_type_def.type_name {
                    let new_val = self.fill_array_recursive(&new_type_def, (*inner_val).clone());
                    self.expanded_arrays.push_back(Expression{expr_type: ExpressionType::Value(new_val.clone()), coords: coords});
                    return Ok((new_type_def, Expression{expr_type: ExpressionType::Value(new_val), coords: coords}));
                } else {
                    return Err(Error::type_er(format!("Cannot assign an expanding array to a value of type {}", new_type_def), coords));
                }
            }
            Ok((new_type_def, expr))
        }
    }

    fn type_check_if(&self, clause: Expression, block: AstBlock, else_block: Option<AstBlock>) -> Result<(ReturnType, AstBlock, Option<AstBlock>), Error> {
        if self.type_check_expr(&clause)?.type_name != Primitive(Bool) {
            return Err(Error::logic("If clause must be a bool expression".into(), clause.coords));
        }
        let (if_flow, block) = self.create_subprogram(None).type_check_block(block)?;
        let (else_flow, else_block) = if let Some(else_block) = else_block {
            let (flow, checked) = self.create_subprogram(None).type_check_block(else_block)?;
            (flow, Some(checked))
        } else {
            (ReturnType::None, None)
        };
        if let (Some(t1), Some(t2)) = (if_flow.t(), else_flow.t()) {
            if t1 != t2 {
                return Err(Error::logic(format!("Return type of if and else block must match: '{}' != '{}'", t1, t2), clause.coords));
            }
        }
        let flow = match (&if_flow, &else_flow) {
            (ReturnType::Full(t), ReturnType::Full(_)) => ReturnType::Full(t.clone()),
            _ => if_flow.t().or(else_flow.t()).cloned().map(ReturnType::Partial).unwrap_or(ReturnType::None),
        };
        Ok((flow, block, else_block))
    }

    fn check_loop_variable(&self, name: &str, coords: Coords) -> Result<(), Error> {
        if self.keywords.contains(name) {
            return Err(Error::type_er(format!("'{}' is a keyword, it cannot be a loop variable", name), coords));
        }
        if self.contains_key(name) {
            return Err(Error::logic(format!("Variable {} is re-defined!", name), coords));
        }
        Ok(())
    }

    fn check_loop_block(&mut self, block: AstBlock, guaranteed_iteration: bool) -> Result<(ReturnType, AstBlock), Error> {
        self.loop_depth += 1;
        let (flow, block) = self.type_check_block(block)?;
        // Inclusive ranges and nonempty arrays always run their first iteration.
        // A break or continue can still bypass an otherwise definite return.
        let flow = if guaranteed_iteration && !Self::exits_current_loop(&block) {
            flow
        } else {
            flow.t().cloned().map(ReturnType::Partial).unwrap_or(ReturnType::None)
        };
        Ok((flow, block))
    }

    fn exits_current_loop(block: &AstBlock) -> bool {
        block.nodes.iter().any(|node| match &node.statement {
            AstStatement::Break | AstStatement::Continue => true,
            AstStatement::If { block, else_block, .. } => {
                Self::exits_current_loop(block) || else_block.as_ref().map(Self::exits_current_loop).unwrap_or(false)
            },
            // Nested loops consume their own break and continue statements.
            _ => false,
        })
    }

    fn type_check_for(&self, val: String, from: Expression, to: Expression, block: AstBlock, coords: Coords) -> Result<(ReturnType, AstBlock), Error> {
        self.check_loop_variable(&val, coords)?;
        if self.type_check_expr(&from)?.type_name != Primitive(Int) {
            return Err(Error::logic("For loop range can only be integer values".into(), from.coords));
        }
        if self.type_check_expr(&to)?.type_name != Primitive(Int) {
            return Err(Error::logic("For loop range can only be integer values".into(), to.coords));
        }
        let mut sub = self.create_subprogram(None);
        sub.scope.variables.insert(val, (Type::typ(Int), from));
        sub.check_loop_block(block, true)
    }

    fn mutable_copy_type(mut typ: Type) -> Type {
        typ.is_const = false;
        if let Array(inner, _) = &mut typ.type_name {
            if let Some(element) = inner.as_mut() {
                *element = Self::mutable_copy_type(element.clone());
            }
        }
        typ
    }

    fn type_check_foreach(&self, val: &str, iterable: &Expression, block: AstBlock, coords: Coords) -> Result<(ReturnType, AstBlock), Error> {
        self.check_loop_variable(val, coords)?;
        let iterable_type = self.type_check_expr(iterable)?;
        let (element_type, size) = match iterable_type.type_name {
            Array(inner, size) => (inner.as_ref().clone().unwrap_or(Type::typ(Int)), size),
            _ => return Err(Error::type_er("For loop elements must come from an array".into(), iterable.coords)),
        };
        let mut sub = self.create_subprogram(None);
        sub.scope.variables.insert(val.to_string(), (Self::mutable_copy_type(element_type), iterable.clone()));
        sub.check_loop_block(block, size > 0)
    }

    fn type_check_while(&self, clause: Expression, block: AstBlock) -> Result<(ReturnType, AstBlock), Error> {
        if self.type_check_expr(&clause)?.type_name != Primitive(Bool) {
            return Err(Error::logic("While clause must be a bool expression".into(), clause.coords));
        }
        let guaranteed_iteration = matches!(&clause.expr_type, ExpressionType::Value(BaseValue { val: BaseValueType::Bool(true), .. }));
        self.create_subprogram(None).check_loop_block(block, guaranteed_iteration)
    }

    fn type_check_length(&self, args: &[Expression], coords: Coords) -> Result<Type, Error> {
        if args.len() != 1 {
            return Err(Error::type_er(format!("len expects 1 argument, got {}", args.len()), coords));
        }
        if !matches!(self.type_check_expr(&args[0])?.type_name, Array(_, _)) {
            return Err(Error::type_er("len expects an array argument".into(), args[0].coords));
        }
        Ok(Type::typ(Int))
    }

    fn check_display_type(typ: &Type, coords: Coords) -> Result<(), Error> {
        match &typ.type_name {
            ExpandingArray(..) => Err(Error::type_er("Array expansion needs a declared size before display or string conversion".into(), coords)),
            Array(inner, _) => {
                if let Some(element_type) = inner.as_ref() {
                    Self::check_display_type(element_type, coords)?;
                }
                Ok(())
            },
            Primitive(_) => Ok(()),
        }
    }

    fn type_check_string_conversion(&self, args: &[Expression], coords: Coords) -> Result<Type, Error> {
        if args.len() != 1 {
            return Err(Error::type_er(format!("string expects 1 argument, got {}", args.len()), coords));
        }
        let typ = self.type_check_expr(&args[0])?;
        Self::check_display_type(&typ, args[0].coords)?;
        Ok(Type::typ(StringType))
    }

    fn type_check_expr(&self, expr : &Expression) -> Result<Type, Error> {
        match &expr.expr_type {
            ExpressionType::Value(base_value) => {
                let expr_type =  self.clone().type_check_baseval(base_value)?;
                Ok(expr_type)
            },
            ExpressionType::Unary(op, inner) => {
                match op {
                    UnaryOperator::UnaryMinus => {
                        let inner_type = self.clone().type_check_expr(&*inner)?;
                        if inner_type.type_name == Primitive(Int) {Ok(Type::typ(Int))} else 
                        if inner_type.type_name == Primitive(Float) {Ok(Type::typ(Float))} else 
                        {Err(Error::type_er(format!("Unary minus can only be applied to types 'int' and 'float', but got {}", inner_type), expr.coords))}
                    },
                    UnaryOperator::NOT => {
                        let inner_type = self.clone().type_check_expr(&*inner)?;
                        if inner_type.type_name == Primitive(Bool) {
                            Ok(Type::typ(Bool))
                        } else {
                            Err(Error::type_er(format!("Unary NOT operator can only be applied to bool expressions, but got {}", inner_type), expr.coords))
                        }
                    },
                    UnaryOperator::Parentheses =>  self.clone().type_check_expr(&*inner),
                }
            },
            ExpressionType::Binary(op, lhs, rhs) => {
                let lhs_type =  self.clone().type_check_expr(&*lhs)?;
                let rhs_type =  self.clone().type_check_expr(&*rhs)?;
                if lhs_type.type_name == Primitive(StringType) || rhs_type.type_name == Primitive(StringType) {
                    if lhs_type.type_name != Primitive(StringType) || rhs_type.type_name != Primitive(StringType) {
                        return Err(Error::type_er("String operations require two string values".into(), expr.coords));
                    }
                    return match op {
                        Operator::Plus => Ok(Type::typ(StringType)),
                        Operator::EQ | Operator::NQ => Ok(Type::typ(Bool)),
                        _ => Err(Error::type_er("Strings support only +, == and !=".into(), expr.coords)),
                    };
                }
                if *op == Operator::AND || *op == Operator::OR {
                    if lhs_type.type_name != Primitive(Bool) {
                        return Err(Error::type_er(format!("Expected bool expression for operator '{:?}', got '{}'", *op, lhs_type), lhs.coords))
                    } else if rhs_type.type_name != Primitive(Bool) {
                        return Err(Error::type_er(format!("Expected bool expression for operator '{:?}', got '{}'", *op, rhs_type), rhs.coords))
                    }
                    Ok(Type::typ(Bool))
                } else {
                    if lhs_type.type_name != Primitive(Int) && lhs_type.type_name != Primitive(Float) {
                        return Err(Error::type_er(format!("Expected int or float expression for operator '{:?}', got '{}'", *op, lhs_type), lhs.coords));
                    }
                    if rhs_type.type_name != Primitive(Int) && rhs_type.type_name!= Primitive(Float) {
                        return Err(Error::type_er(format!("Expected int or float expression for operator '{:?}', got '{}'", *op, rhs_type), rhs.coords));
                    }
                    if !is_arith(*op) {
                        return Ok(Type::typ(Bool))
                    }
                    if lhs_type.type_name == Primitive(Float) || rhs_type.type_name == Primitive(Float) {
                        return Ok(Type::typ(Float))
                    }
                    Ok(Type::typ(Int))
                }
            },
        }
    }

    fn recursive_type_check_var(&self, tp: &Type, depth: usize, coords: Coords) -> Result<Type, Error> {
        if let Array(inner_type, _) = &tp.type_name {
            if let Some(inner) = inner_type.as_ref() {
                if depth == 1 {
                    return Ok(inner.clone());
                } else {
                    return self.recursive_type_check_var(inner, depth - 1, coords);
                }
            } else {
                return Err(Error::type_er(String::from("Array type is not defined"), coords));
            }
        }
        Err(Error::type_er(String::from("Expected an array type"), coords))
    }

    fn type_check_var(&self, var: &VariableCall, coords: Coords) -> Result<Type, Error> {
        if let VariableCall::ArrayCall(_, indices) = var {
            for index in indices {
                let expression = index.clone().to_expr();
                if self.type_check_expr(&expression)?.type_name != Primitive(Int) {
                    return Err(Error::type_er("Array indices must be integers".into(), expression.coords));
                }
            }
        }
        self.type_check_var_shape(var, coords)
    }

    fn type_check_var_shape(&self, var: &VariableCall, coords: Coords) -> Result<Type, Error> {
        let (name, depth) = match var {
            VariableCall::Name(name) => (name, 0),
            VariableCall::ArrayCall(name, inds) => (name, inds.len())
        };
        if self.keywords.contains(name) {
            return Err(Error::type_er(format!("'{}' is a keyword, it cannot be a name of a variable", name), coords));
        }
        if let Some((tp, _)) = self.get(name) {
            if depth == 0 { 
                return Ok(tp.clone());
            } else {
                return self.recursive_type_check_var(tp, depth, coords);
            }
        } else {
            Err(Error::logic(format!("Variable {} is not defined!", var), coords))
        }
    }

    // abs is generic over numbers: abs(int) -> int, abs(float) -> float
    fn type_check_abs(&self, args: &[Expression], coords: Coords) -> Result<Type, Error> {
        if args.len() != 1 {
            return Err(Error::type_er(format!("Function 'abs' expects 1 argument, but got {}", args.len()), coords));
        }
        let arg_type = self.type_check_expr(&args[0])?;
        match arg_type.type_name {
            Primitive(Int) => Ok(Type::typ(Int)),
            Primitive(Float) => Ok(Type::typ(Float)),
            _ => Err(Error::type_er(format!("Function 'abs' expects argument 'value' of type 'int' or 'float', but got '{}'", arg_type), coords)),
        }
    }

    fn type_check_baseval(&self, base : &BaseValue) -> Result<Type, Error> {
        use BaseType::*;
        let coords = base.coords;
        match &base.val {
            BaseValueType::Id(var) => self.type_check_var(&var, coords),
            BaseValueType::Int(_) => Ok(Type::typ(Int)),
            BaseValueType::Bool(_) => Ok(Type::typ(Bool)),
            BaseValueType::Color(..) => Ok(Type::typ(Color)),
            BaseValueType::RandomColor(_) => Ok(Type::typ(Color)),
            BaseValueType::Float(_) => Ok(Type::typ(Float)),
            BaseValueType::Array(arr) => {
                let types: Result<Vec<Type>, Error> = arr.iter()
                    .map(|item| self.type_check_baseval(item))
                    .collect();
                let types = types?;
                if types.is_empty() {
                    return Ok(Type{type_name:Array(Box::new(None), 0), is_const: false});
                }
                let inner_type = &types.first().unwrap().clone();
    
                if let Some(outsider) = types.iter().find(|t| t.type_name != inner_type.type_name) {
                    return Err(Error::type_er(format!("Array elements must all be of type '{}', got '{}'", inner_type, outsider), base.coords));
                }
                Ok(Type{type_name:Array(Box::new(Some(inner_type.clone())), arr.len()), is_const: false})
            },
            BaseValueType::ExpandingArray(val) => Ok(Type{type_name:ExpandingArray(Arc::new(self.type_check_baseval(&val.clone())?), val.clone()), is_const: false}),
            BaseValueType::FunctionCall(name,arg_list, return_type ) => {
                if name == "len" {
                    return self.type_check_length(arg_list, base.coords);
                }
                if name == "string" {
                    return self.type_check_string_conversion(arg_list, base.coords);
                }
                if name == "abs" {
                    return self.type_check_abs(arg_list, base.coords);
                }
                match self.function_defs.get(name) {
                    None => Err(Error::type_er(format!("Unknown function '{}'", name), base.coords)),
                    Some((arg_defs, actual_return_type)) => {
                        let Some(actual_return_type) = actual_return_type else {
                            return Err(Error::type_er(format!("Function {} has no return type", name), base.coords));
                        };
                        if arg_list.len() != arg_defs.len() {
                            return Err(Error::type_er(format!("Funcion '{}' expects {} arguments, but got {}", name, arg_defs.len(), arg_list.len()), base.coords))
                        }
                        for (i, (arg_name, arg_def)) in arg_defs.iter().enumerate() {
                            let expr_type = self.type_check_expr(arg_list.get(i).unwrap())?;
                            if !arg_def.can_assign(&expr_type) {
                                return Err(Error::type_er(format!("Funcion '{}' expects argument '{}' of type '{}', but got '{}'", name, arg_name, arg_def.to_string(), expr_type.to_string()), base.coords));
                            }
                        } 
                        Ok(actual_return_type.clone())
                    }
                }
            }
            BaseValueType::StringVal(_) => Ok(Type::typ(StringType)),
        }
    }

}
