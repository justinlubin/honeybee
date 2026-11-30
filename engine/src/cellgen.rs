//! # Cell generation
//!
//! This module translates expressions into cells akin to Jupyter notebook
//! cells. In addition to standard code cells, there are hole cells and "choice"
//! cells. A choice cell fills a hole cell with the possible options returned
//! by Programming by Navigation and can be used by the frontend to display
//! the possible steps to take.

use crate::core::*;
use crate::top_down;

use convert_case::Casing;
use indexmap::{IndexMap, IndexSet};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

////////////////////////////////////////////////////////////////////////////////
// Core types

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MetadataChoice {
    pub metadata: IndexMap<String, Value>,
    pub choice_index: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FunctionChoice {
    pub function_title: String,
    pub function_description: Option<String>,
    pub function_name: String,
    pub code: Option<String>,
    pub metadata_choices: Vec<MetadataChoice>,
    pub info: Option<toml::Table>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum Cell {
    Code {
        title: String,
        description: String,
        code: String,
        open_when_editing: bool,
        open_when_exporting: bool,
        has_path: bool,
        priority: usize,
        number_id: Option<String>,
        info: Option<toml::Table>,
        phase: Option<i64>,
        var_name_function_name: Option<(String, String)>,
    },
    Hole {
        var_name: String,
        hole_name: top_down::HoleName,
        code: Option<String>,
    },
    Choice {
        var_name: String,
        type_title: String,
        type_description: Option<String>,
        function_choices: Vec<FunctionChoice>,
        info: Option<toml::Table>,
        phase: Option<i64>,
    },
}

impl Cell {
    // fn has_output(&self) -> bool {
    //     match self {
    //         Self::Code { has_path, .. } => *has_path,
    //         Self::Hole { .. } => true,
    //         Self::Choice { .. } => true,
    //     }
    // }

    fn priority(&self) -> usize {
        match self {
            Cell::Code { priority, .. } => *priority,
            Cell::Hole { .. } => 3,
            Cell::Choice { .. } => 3,
        }
    }

    fn phase(&self) -> i64 {
        match self {
            Cell::Code { phase, .. } => phase.unwrap_or(i64::MAX),
            Cell::Hole { .. } => -2,
            Cell::Choice { phase, .. } => phase.unwrap_or(-1),
        }
    }
}

////////////////////////////////////////////////////////////////////////////////
// Helpers

/// Translate a value to a Python string
pub fn python_value(v: &Value) -> String {
    match v {
        Value::Bool(true) => "True".to_owned(),
        Value::Bool(false) => "False".to_owned(),
        Value::Int(i) => i.to_string(),
        Value::Str(s) => format!("\"{}\"", s).to_owned(),
    }
}

struct Bashify;

impl regex::Replacer for Bashify {
    fn replace_append(&mut self, caps: &regex::Captures<'_>, dst: &mut String) {
        let overall = &caps[0];
        let indent = overall.len() - overall.trim_start().len();
        let base = format!("!{}", &caps[1].replace(r#"\\"#, r#"\"#).trim());
        let mut lines = vec![];
        let mut current_indent = indent;
        for line in base.split("\n") {
            lines.push(" ".repeat(current_indent) + line.trim());
            current_indent = indent + 4;
        }
        dst.push_str(&lines.join("\n"))
    }
}

fn bashify(s: &str) -> String {
    let re = Regex::new(r#" *__hb_bash\(f"""((.|\n)*?)"""\)"#).unwrap();
    return re.replace_all(&s, Bashify).into();
}

fn make_var_name(s: &str) -> String {
    return s.to_case(convert_case::Case::Constant);
}

fn make_code_preview(code: &str) -> String {
    return bashify(code);
}

////////////////////////////////////////////////////////////////////////////////
// Cell generation

struct Context<'a> {
    library: &'a Library,
    cells: Vec<Cell>,
    fresh_counter: HashMap<String, usize>,
    used_types: IndexSet<MetName>,
    used_functions: IndexSet<BaseFunction>,
    erase_static: bool,
    check_already_exists: bool,
    show_props: bool,
}

impl<'a> Context<'a> {
    fn fresh_var(&mut self, prefix: &str) -> String {
        let c = self.fresh_counter.entry(prefix.to_owned()).or_insert(1);
        let s = format!(
            "__HB_{}{}",
            prefix,
            if *c > 1 {
                format!("{}", *c)
            } else {
                "".to_owned()
            }
        );
        *c += 1;
        s
    }

    fn description(f_sig: &FunctionSignature) -> String {
        let mut ret = "".to_owned();

        match f_sig.info_string("description") {
            Some(desc) => ret += &format!("{}\n\n", desc),
            None => (),
        }

        let mut citations = vec![];

        match f_sig.info_string("citation") {
            Some(cit) => citations.push(cit),
            None => (),
        }

        match f_sig.info_array("additional_citations") {
            Some(cits) => {
                for cit in cits {
                    match cit.as_str() {
                        Some(cit_str) => citations.push(cit_str.to_owned()),
                        None => (),
                    }
                }
            }
            None => (),
        }

        if !citations.is_empty() {
            ret += "**Please cite:**\n\n";
            for cit in citations {
                ret += &format!("- {}\n", cit);
            }
        }

        ret.trim().to_owned()
    }

    fn body_code(
        &self,
        var_name: &str,
        type_name: &str,
        metadata: &Vec<(String, String)>,
        args: &Vec<(String, String)>,
        implementation: Option<String>,
    ) -> String {
        let mut s = "".to_owned();

        if !self.erase_static || implementation.is_none() {
            s += &format!("{} = {}(", var_name, type_name);
            let mut needs_newline = false;
            if implementation.is_some() {
                needs_newline = true;
                s += &format!("\n    path={}.path,", var_name);
            }
            if !metadata.is_empty() {
                needs_newline = true;
                s += &metadata
                    .into_iter()
                    .map(|(lhs, rhs)| format!("\n    {}={},", lhs, rhs))
                    .collect::<Vec<_>>()
                    .join("");
            }
            if needs_newline {
                s += "\n";
            }
            s += ")";
        }

        match implementation {
            Some(imp) => {
                if self.check_already_exists {
                    s += &format!("\n\nif needs_to_run({}.path):\n", var_name);
                } else {
                    s += &format!(
                        "{}{}{}\n\n",
                        r#"bash(f"""mkdir -p {"#, var_name, r#".path}""")"#
                    );
                }

                let new_imp = if self.check_already_exists {
                    imp.lines()
                        .map(|s| format!("    {}\n", s))
                        .collect::<Vec<_>>()
                        .join("")
                } else {
                    imp
                };

                let mut new_imp = new_imp.replace("__hb_ret", var_name);

                for (lhs, rhs) in args {
                    new_imp = new_imp.replace(&format!("__hb_{}", lhs), rhs)
                }

                let new_imp = bashify(&new_imp);

                s += &new_imp;
            }
            None => (),
        };

        s.trim().to_owned()
    }

    fn exp(&mut self, var_name: &str, e: &Exp) {
        match e {
            top_down::Sketch::Hole(h) => {
                self.cells.push(Cell::Hole {
                    var_name: var_name.to_owned(),
                    hole_name: *h,
                    code: None,
                });
                // self.paths.insert(
                //     var_name.to_owned(),
                //     "<<<previous step>>>".to_owned(),
                // );
            }
            top_down::Sketch::App(f, args) => {
                let f_sig = self.library.functions.get(&f.name).unwrap();

                let input = is_input(&self.library, &f_sig.ret);

                if input && !self.show_props {
                    return;
                }

                self.used_types.insert(f_sig.ret.clone());
                self.used_functions.insert(f.name.clone());

                let ret = self.library.types.get(&f_sig.ret).unwrap();

                let mut arg_strings = vec![];
                for (fp, arg) in args {
                    let mn = f_sig.params.get(fp).unwrap().clone();
                    let arg_sig = self.library.types.get(&mn).unwrap();
                    let arg_var = self.fresh_var(
                        &arg_sig
                            .info_string("var_name")
                            .unwrap_or(make_var_name(&mn.0)),
                    );
                    self.exp(&arg_var, arg);
                    arg_strings.push((fp.0.clone(), arg_var));
                }

                let implementation = f_sig.info_string("code");
                let info = ret.info.clone();

                self.cells.push(Cell::Code {
                    number_id: None, // Will get set in finalize()
                    has_path: implementation.is_some(),
                    priority: if input {
                        2
                    } else if implementation.is_some() {
                        3
                    } else {
                        1
                    },
                    title: format!(
                        "{}{}",
                        if input { "Input: " } else { "" },
                        f_sig.info_string("title").unwrap_or(f.name.0.clone())
                    ),
                    description: Self::description(f_sig),
                    code: self.body_code(
                        var_name,
                        &f_sig.ret.0,
                        &f.metadata
                            .iter()
                            .map(|(mp, v)| (mp.0.clone(), python_value(v)))
                            .collect(),
                        &arg_strings,
                        implementation,
                    ),
                    open_when_editing: true,
                    open_when_exporting: true,
                    phase: get_phase(&info),
                    info,
                    var_name_function_name: Some((
                        var_name.to_owned(),
                        f.name.0.clone(),
                    )),
                });

                // let path_prefix = format!("output/{}-", number_id);
                // let path = format!("{}{}", path_prefix, function_name);
                // self.paths.insert(var_name.to_owned(), path);
            }
        }
    }

    fn preamble(&mut self) {
        // Hyperparameters

        let mut hyperparameters = IndexMap::new();
        for f in self.used_functions.iter().rev() {
            match self
                .library
                .functions
                .get(f)
                .unwrap()
                .info_array("hyperparameters")
            {
                Some(hs) => {
                    for value in hs {
                        let map = value.as_table().unwrap();
                        let name = map
                            .get("name")
                            .unwrap()
                            .as_str()
                            .unwrap()
                            .to_owned();
                        let default = map
                            .get("default")
                            .unwrap()
                            .as_str()
                            .unwrap()
                            .to_owned();
                        let comment = map
                            .get("comment")
                            .unwrap()
                            .as_str()
                            .unwrap()
                            .to_owned();
                        hyperparameters.insert(name, (default, comment));
                    }
                }
                None => (),
            }
        }

        let mut hp_code = "".to_owned();

        for (name, (default, comment)) in hyperparameters {
            hp_code += &format!(
                "# {} (default: {})\n{} = {}\n\n",
                comment, default, name, default
            );
        }

        self.cells.insert(
            0,
            Cell::Code {
                number_id: None,
                title: "Parameters".to_owned(),
                code: hp_code.trim().to_owned(),
                description: "Before running your code, please set the following parameters!".to_owned(),
                open_when_editing: true,
                open_when_exporting: true,
                has_path: false,
                priority: 0,
                info: None,
                phase: None,
                var_name_function_name: None,
            },
        );

        // Preamble

        let mut pr_code = "".to_owned();

        match &self.library.preamble {
            Some(pre) => {
                for p in pre {
                    let content = match p.get("content") {
                        Some(c) => c,
                        None => continue,
                    };
                    pr_code += &format!("{}\n\n", content)
                }
            }
            None => (),
        }

        for t in self.used_types.iter().rev() {
            if self.erase_static && !is_input(&self.library, t) {
                continue;
            }
            match self.library.types.get(t).unwrap().info_string("code") {
                Some(type_code) => pr_code += &format!("{}\n\n", type_code),
                None => (),
            }
        }

        // Keep in separate "environment.py" file for now
        // self.cells.insert(
        //     1,
        //     Cell::Code {
        //         number_id: None,
        //         title: "Initialization code".to_owned(),
        //         code: pr_code.trim().to_owned(),
        //         description: "This cell defines some \"helper\" functions to glue things together, like running commands and getting file paths. **The actual computational analysis pipeline starts in the cell after this one!**".to_owned(),
        //         open_when_editing: false,
        //         open_when_exporting: false,
        //         has_path: false,
        //         priority: 0,
        //         info: None,
        //         phase: None,
        //         var_name_function_name: None,
        //     },
        // );
    }
}

fn is_input(library: &Library, mn: &MetName) -> bool {
    library.props.contains_key(&MetName(format!("P_{}", mn.0)))
}

fn get_erase_static(library: &Library) -> Option<bool> {
    library.config.as_ref()?.get("erase_static")?.as_bool()
}

fn get_check_already_exists(library: &Library) -> Option<bool> {
    library
        .config
        .as_ref()?
        .get("check_already_exists")?
        .as_bool()
}

fn get_phase(info: &Option<toml::Table>) -> Option<i64> {
    match info {
        Some(inf) => match inf.get("phase") {
            Some(toml::Value::Integer(n)) => Some(*n),
            _ => None,
        },
        None => None,
    }
}

fn path_format(number_id: usize, function_name: &str) -> String {
    format!("output/{:03}-{}", number_id * 10, function_name)
}

fn finalize(cells: &mut Vec<Cell>, sound: bool) -> HashMap<String, String> {
    let mut paths = HashMap::new();

    if sound {
        cells.sort_by_key(|c| (c.priority(), c.phase()));
    }

    let mut i = 0;
    for c in cells {
        match c {
            Cell::Code {
                var_name_function_name,
                ..
            } => match var_name_function_name {
                Some((var_name, function_name)) => {
                    paths.insert(
                        var_name.clone(),
                        path_format(i, function_name),
                    );
                    i += 1;
                }
                None => (),
            },
            Cell::Hole { var_name, .. } => {
                paths.insert(var_name.clone(), "$todo".to_owned());
            }
            Cell::Choice { .. } => (),
        }
    }

    paths
}

pub fn exp(library: &Library, e: &Exp, sound: bool) -> Vec<Cell> {
    let mut ctx = Context {
        library,
        cells: vec![],
        fresh_counter: HashMap::new(),
        used_types: IndexSet::new(),
        used_functions: IndexSet::new(),
        erase_static: get_erase_static(library) == Some(true),
        check_already_exists: get_check_already_exists(library) == Some(true),
        show_props: false,
    };

    ctx.exp("GOAL", e);
    ctx.preamble();

    let mut cells = ctx.cells;

    let paths = finalize(&mut cells, sound);

    for cell in &mut cells {
        match cell {
            Cell::Code { code, .. } => {
                *code = post_process(&paths, code, ctx.erase_static)
            }
            Cell::Hole {
                code, hole_name, ..
            } => *code = Some(format!("?{}", hole_name)),
            Cell::Choice {
                function_choices, ..
            } => {
                for fc in function_choices {
                    fc.code = fc
                        .code
                        .as_ref()
                        .map(|c| post_process(&paths, c, ctx.erase_static));
                }
            }
        }
    }

    cells
}

fn post_process(
    paths: &HashMap<String, String>,
    code: &str,
    erase_static: bool,
) -> String {
    let mut ret = code.to_owned();
    if erase_static {
        for (var, val) in paths {
            ret = ret.replace(&format!("{{{}.path}}", var), val);
            ret =
                ret.replace(&format!("{}.path", var), &format!("\"{}\"", val));
        }
    }
    // ret = ret.replace("__HB_", "");
    ret
}

////////////////////////////////////////////////////////////////////////////////
// Cell filling

fn collate_choices(
    lib: &Library,
    choices: &Vec<top_down::TopDownStep<ParameterizedFunction>>,
) -> Result<
    HashMap<
        top_down::HoleName,
        (
            String,
            Option<String>,
            Vec<FunctionChoice>,
            Option<toml::Table>,
        ),
    >,
    String,
> {
    let mut ret: HashMap<
        top_down::HoleName,
        (
            String,
            Option<String>,
            HashMap<String, FunctionChoice>,
            Option<toml::Table>,
        ),
    > = HashMap::new();

    for (choice_index, choice) in choices.iter().enumerate() {
        match choice {
            top_down::TopDownStep::Extend(h, f, _args) => {
                let f_sig = lib.functions.get(&f.name).unwrap();
                let ret_sig = lib.types.get(&f_sig.ret).unwrap();

                let type_title =
                    ret_sig.info_string("title").unwrap_or(f_sig.ret.0.clone());
                let type_description = ret_sig.info_string("description");

                let function_title =
                    f_sig.info_string("title").unwrap_or(f.name.0.clone());
                let function_description = f_sig.info_string("description");

                let (_, _, fc_map, _) = ret.entry(*h).or_insert_with(|| {
                    (
                        type_title,
                        type_description,
                        HashMap::new(),
                        ret_sig.info.clone(),
                    )
                });

                let fc = fc_map.entry(f.name.0.clone()).or_insert_with(|| {
                    FunctionChoice {
                        function_title,
                        function_description,
                        function_name: f.name.0.clone(),
                        code: f_sig
                            .info_string("code")
                            .map(|s| make_code_preview(&s)),
                        metadata_choices: vec![],
                        info: f_sig.info.clone(),
                    }
                });

                fc.metadata_choices.push(MetadataChoice {
                    metadata: f
                        .metadata
                        .iter()
                        .map(|(mp, v)| (mp.0.clone(), v.clone()))
                        .collect(),
                    choice_index,
                });
            }
            top_down::TopDownStep::Seq(..) => {
                return Err("Sequenced steps unsupported".to_owned())
            }
        }
    }

    Ok(ret
        .into_iter()
        .map(|(h, (t, d, fmap, ri))| {
            (
                h,
                (
                    t,
                    d,
                    {
                        let mut v = fmap.into_values().collect::<Vec<_>>();
                        v.sort_by(|fc1, fc2| {
                            fc1.function_title
                                .to_lowercase()
                                .cmp(&fc2.function_title.to_lowercase())
                        });
                        v
                    },
                    ri,
                ),
            )
        })
        .collect::<HashMap<_, _>>())
}

pub fn fill(
    lib: &Library,
    choices: &Vec<top_down::TopDownStep<ParameterizedFunction>>,
    mut cells: Vec<Cell>,
    sound: bool,
) -> Result<Vec<Cell>, String> {
    let mut collated_choices = collate_choices(lib, choices)?;
    for cell in &mut cells {
        match cell {
            Cell::Hole {
                var_name,
                hole_name,
                code: _,
            } => {
                let (type_title, type_description, function_choices, info) =
                    collated_choices.remove(hole_name).ok_or(
                        format!("No choices for hole {}", hole_name).to_owned(),
                    )?;

                *cell = Cell::Choice {
                    var_name: std::mem::take(var_name),
                    type_title,
                    type_description,
                    function_choices,
                    phase: get_phase(&info),
                    info,
                }
            }
            Cell::Choice { .. } => {
                return Err(
                    "Cannot fill cells that already have choices".to_owned()
                )
            }
            Cell::Code { .. } => (),
        }
    }

    let _ = finalize(&mut cells, sound);

    Ok(cells)
}
