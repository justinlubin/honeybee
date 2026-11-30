//! # Code generation
//!
//! This is the backend of the backend! After Programming By Navigation is
//! performed, this module can be used to generate actual code (e.g., Python).

use crate::cellgen;
use crate::core::*;
use crate::top_down;

use serde_json::json;
use std::collections::HashMap;

////////////////////////////////////////////////////////////////////////////////
// Core types

/// Code generators
pub trait Codegen {
    fn exp(&self, e: &Exp) -> Result<String, String>;
}

////////////////////////////////////////////////////////////////////////////////
// Plain-text notebook style

/// Translate an expression into a straight-line list of plain-text cells
pub fn plain_text_notebook(lib: &Library, e: &Exp) -> String {
    let mut ret = "".to_owned();

    let cells = cellgen::exp(lib, e, true);

    for cell in cells {
        ret += &match cell {
            cellgen::Cell::Code { title, code, .. } => {
                format!("# %% ###########################################################################\n# {}\n\n{}", title, code)
            }
            cellgen::Cell::Hole {
                var_name,
                hole_name,
                code,
            } => match code {
                Some(code) => format!("# %%\n\n{}", code),
                None => format!(
                    "# %%\n\n{} = ?{}\n{}",
                    var_name, hole_name, var_name
                ),
            },
            cellgen::Cell::Choice { var_name, .. } => {
                format!("# %%\n\n{} = <choice>\n{}", var_name, var_name)
            }
        };

        ret += "\n\n";
    }

    ret.trim().to_owned()
}

pub struct PlainTextNotebook {
    library: Library,
}

impl PlainTextNotebook {
    pub fn new(library: Library) -> Self {
        PlainTextNotebook { library }
    }
}

impl Codegen for PlainTextNotebook {
    fn exp(&self, e: &Exp) -> Result<String, String> {
        Ok(plain_text_notebook(&self.library, &e))
    }
}

////////////////////////////////////////////////////////////////////////////////
// Jupyter Notebook style

const INCLUDE_HONEYBEE_CITATION: bool = false;

fn get_name(lib: &Library) -> Option<&str> {
    lib.config.as_ref()?.get("name")?.as_str()
}

pub fn jupyter_notebook(lib: &Library, e: &Exp, sound: bool) -> String {
    let mut cells: Vec<ipynb::Cell> = cellgen::exp(lib, e, sound)
        .into_iter()
        .enumerate()
        .flat_map(|(i, cell)| match cell {
            cellgen::Cell::Code {
                title,
                description,
                code,
                open_when_exporting,
                number_id,
                ..
            } => {
                if code.trim().is_empty() {
                    vec![]
                } else {
                    let number_id_prefix = match number_id {
                        Some(id) => id + " ",
                        None => "".to_owned(),
                    };

                    let header = match description.strip_prefix("# ") {
                        Some(rest) => {
                            format!("# {}{}", number_id_prefix, rest)
                        }
                        None => {
                            format!(
                                "# {}{}\n\n{}",
                                number_id_prefix, title, description
                            )
                        }
                    };

                    vec![
                        ipynb::Cell::Markdown(ipynb::MarkdownCell {
                            metadata: HashMap::new(),
                            source: vec![header],
                            id: Some(format!("{}", 2 * i)),
                            attachments: Some(HashMap::new()),
                        }),
                        ipynb::Cell::Code(ipynb::CodeCell {
                            metadata: if open_when_exporting {
                                HashMap::new()
                            } else {
                                HashMap::from([(
                                    "jupyter".to_owned(),
                                    json!({ "source_hidden": true }),
                                )])
                            },
                            source: vec![code],
                            id: Some(format!("{}", 2 * i + 1)),
                            execution_count: None,
                            outputs: vec![],
                        }),
                    ]
                }
            }
            cellgen::Cell::Hole {
                hole_name,
                var_name: _,
                code: _,
            } => {
                vec![ipynb::Cell::Code(ipynb::CodeCell {
                    metadata: HashMap::new(),
                    source: vec![format!(
                        "raise ValueError(\"Hole cell {}\")",
                        hole_name
                    )],
                    id: Some(format!("{}", 2 * i)),
                    execution_count: None,
                    outputs: vec![],
                })]
            }
            cellgen::Cell::Choice { .. } => {
                vec![ipynb::Cell::Code(ipynb::CodeCell {
                    metadata: HashMap::new(),
                    source: vec![format!("raise ValueError(\"Choice cell\")")],
                    id: Some(format!("{}", 2 * i)),
                    execution_count: None,
                    outputs: vec![],
                })]
            }
        })
        .collect();

    let name = match get_name(lib) {
        Some(n) => format!(" with the {}", n),
        None => "".to_owned(),
    };

    if INCLUDE_HONEYBEE_CITATION {
        cells.insert(
            0,
            ipynb::Cell::Markdown(ipynb::MarkdownCell {
                metadata: HashMap::new(),
                id: Some("start".to_owned()),
                attachments: Some(HashMap::new()),
                source: vec![
                    format!(
                        "Script originally created using [Honeybee](https://honeybee-lang.org){}.\n\n",
                        name,
                    ),
                    "**Please cite:** Justin Lubin, Parker Ziegler, and Sarah E. Chasins. 2025. Programming by Navigation. Proc. ACM Program. Lang. 9, PLDI, Article 165 (June 2025), 28 pages. https://doi.org/10.1145/3729264".to_owned()],
            }),
        );
    }

    cells.insert(
        0,
        ipynb::Cell::Code(ipynb::CodeCell {
            metadata: HashMap::new(),
            source: vec!["from environment import *".to_owned()],
            id: Some("environment_import".to_owned()),
            execution_count: None,
            outputs: vec![],
        }),
    );

    serde_json::to_string(&ipynb::Notebook {
        cells,
        metadata: HashMap::new(),
        nbformat: 4,
        nbformat_minor: 5,
    })
    .unwrap()
}

pub struct JupyterNotebook {
    library: Library,
}

impl JupyterNotebook {
    pub fn new(library: Library) -> Self {
        JupyterNotebook { library }
    }
}

impl Codegen for JupyterNotebook {
    fn exp(&self, e: &Exp) -> Result<String, String> {
        Ok(jupyter_notebook(&self.library, &e, true))
    }
}

////////////////////////////////////////////////////////////////////////////////
// Simple style

/// Translate an expression into a (nested) multi-line Python expression (simple
/// style). This is helpful for quickly getting an overview or debugging.
pub struct Simple {
    pub indent: usize,
    pub color: bool,
}

impl Simple {
    fn exp_helper(&self, e: &Exp, indent_offset: usize) -> String {
        match e {
            top_down::Sketch::Hole(h) => {
                if self.color {
                    top_down::pretty_hole_string(*h)
                } else {
                    top_down::plain_hole_string(*h)
                }
            }
            top_down::Sketch::App(f, args) => {
                format!(
                    "{}({}\n{}_metadata={{{}}}\n{})",
                    f.name.0,
                    args.iter()
                        .map(|(fp, arg)| format!(
                            "\n{}{}={},",
                            "  ".repeat(self.indent + indent_offset + 1),
                            fp.0,
                            self.exp_helper(arg, indent_offset + 1)
                        ))
                        .collect::<Vec<_>>()
                        .join(""),
                    "  ".repeat(self.indent + indent_offset + 1),
                    f.metadata
                        .iter()
                        .map(|(mp, v)| format!(
                            "{}={}",
                            mp.0,
                            cellgen::python_value(v)
                        ))
                        .collect::<Vec<_>>()
                        .join(", "),
                    "  ".repeat(self.indent + indent_offset)
                )
            }
        }
    }

    /// Translate an expression into a single-line Python expression (simple
    /// style). This is an extra goody mostly for CLI purposes (should probably
    /// be deprecated and replaced with a better way to display options).
    pub fn single(e: &Exp) -> String {
        match e {
            top_down::Sketch::Hole(h) => top_down::pretty_hole_string(*h),
            top_down::Sketch::App(f, args) => {
                format!(
                    "{}({}{}_metadata={{{}}})",
                    f.name.0,
                    args.iter()
                        .map(|(fp, arg)| format!(
                            "{}={}",
                            fp.0,
                            Self::single(arg)
                        ))
                        .collect::<Vec<_>>()
                        .join(", "),
                    if args.is_empty() { "" } else { ", " },
                    f.metadata
                        .iter()
                        .map(|(mp, v)| format!(
                            "{}={}",
                            mp.0,
                            cellgen::python_value(v)
                        ))
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            }
        }
    }
}

impl Codegen for Simple {
    fn exp(&self, e: &Exp) -> Result<String, String> {
        Ok("  ".repeat(self.indent) + &self.exp_helper(e, 0))
    }
}
