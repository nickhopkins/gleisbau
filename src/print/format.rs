//! Formatting of commits for usage with an ANSI color terminal

use chrono::{FixedOffset, Local, TimeZone};
use git2::{Commit, Time};
use lazy_static::lazy_static;
use regex::Regex;
use std::cmp::{max, min};
use std::fmt::Write;
use std::iter::zip;
use std::str::FromStr;
use textwrap::Options;
use yansi::Paint;

/// Commit formatting options.
#[derive(Ord, PartialOrd, Eq, PartialEq)]
pub enum CommitFormat {
    OneLine,
    TableLine,
    Short,
    Medium,
    Full,
    Format(String),
}

impl FromStr for CommitFormat {
    type Err = String;

    fn from_str(str: &str) -> Result<Self, Self::Err> {
        match str {
            "oneline" | "o" => Ok(CommitFormat::OneLine),
            "tableline" | "t" => Ok(CommitFormat::TableLine),
            "short" | "s" => Ok(CommitFormat::Short),
            "medium" | "m" => Ok(CommitFormat::Medium),
            "full" | "f" => Ok(CommitFormat::Full),
            str => Ok(CommitFormat::Format(str.to_string())),
        }
    }
}

const NEW_LINE: usize = 0;
const HASH: usize = 1;
const HASH_ABBREV: usize = 2;
const PARENT_HASHES: usize = 3;
const PARENT_HASHES_ABBREV: usize = 4;
const REFS: usize = 5;
const SUBJECT: usize = 6;
const AUTHOR: usize = 7;
const AUTHOR_EMAIL: usize = 8;
const AUTHOR_DATE: usize = 9;
const AUTHOR_DATE_SHORT: usize = 10;
const AUTHOR_DATE_RELATIVE: usize = 11;
const COMMITTER: usize = 12;
const COMMITTER_EMAIL: usize = 13;
const COMMITTER_DATE: usize = 14;
const COMMITTER_DATE_SHORT: usize = 15;
const COMMITTER_DATE_RELATIVE: usize = 16;
const BODY: usize = 17;
const BODY_RAW: usize = 18;

const MODE_SPACE: usize = 1;
const MODE_PLUS: usize = 2;
const MODE_MINUS: usize = 3;

lazy_static! {
    pub static ref PLACEHOLDERS: Vec<[String; 4]> = {
        let base = vec![
            "n", "H", "h", "P", "p", "d", "s", "an", "ae", "ad", "as", "ar", "cn", "ce", "cd",
            "cs", "cr", "b", "B",
        ];
        base.iter()
            .map(|b| {
                [
                    format!("%{}", b),
                    format!("% {}", b),
                    format!("%+{}", b),
                    format!("%-{}", b),
                ]
            })
            .collect()
    };
}

/// Format a commit for `CommitFormat::Format(String)`.
pub fn format_commit(
    format: &str,
    commit: &Commit,
    branches: String,
    wrapping: &Option<Options>,
    hash_color: Option<u8>,
) -> Result<Vec<String>, String> {
    // Find replacements
    let mut replacements = vec![];
    for (idx, arr) in PLACEHOLDERS.iter().enumerate() {
        let mut curr = 0;
        loop {
            let mut found = false;
            for (mode, str) in arr.iter().enumerate() {
                if let Some(start) = &format[curr..].find(str) {
                    replacements.push((curr + start, str.len(), idx, mode));
                    curr += start + str.len();
                    found = true;
                    break;
                }
            }
            if !found {
                break;
            }
        }
    }
    replacements.sort_by_key(|p| p.0);

    // Generate formatted lines
    let mut lines = vec![];
    let mut out = String::new();
    let mut formatter = CommitFieldFormatter::new(
        commit, &branches, hash_color, wrapping, &mut out, &mut lines,
    );

    let mut curr = 0;
    for &(start, len, idx, mode) in &replacements {
        formatter.out.push_str(&format[curr..start]);
        formatter.format_field(idx, mode)?;
        curr = start + len;
    }
    formatter.out.push_str(&format[curr..]);
    formatter.finalize_tail();
    Ok(lines)
}

struct CommitFieldFormatter<'a> {
    commit: &'a Commit<'a>,
    branches: &'a str,
    hash_color: Option<u8>,
    wrapping: &'a Option<Options<'a>>,
    out: &'a mut String,
    lines: &'a mut Vec<String>,
}

impl<'a> CommitFieldFormatter<'a> {
    fn new(
        commit: &'a Commit,
        branches: &'a str,
        hash_color: Option<u8>,
        wrapping: &'a Option<Options>,
        out: &'a mut String,
        lines: &'a mut Vec<String>,
    ) -> Self {
        Self {
            commit,
            branches,
            hash_color,
            wrapping,
            out,
            lines,
        }
    }

    fn handle_mode(&mut self, mode: usize, field_has_content: bool) {
        match mode {
            MODE_SPACE => {
                if field_has_content {
                    self.out.push(' ');
                }
            }
            MODE_PLUS => {
                if field_has_content {
                    self.add_line();
                }
            }
            MODE_MINUS if !field_has_content => {
                *self.out = remove_empty_lines(self.lines, self.out.clone());
            }
            _ => {}
        }
    }

    pub fn format_field(&mut self, idx: usize, mode: usize) -> Result<(), String> {
        match idx {
            NEW_LINE => self.add_line(),
            HASH => self.format_hash(mode),
            HASH_ABBREV => self.format_hash_abbrev(mode),
            PARENT_HASHES => self.format_parent_hashes(mode)?,
            PARENT_HASHES_ABBREV => self.format_parent_hashes_abbrev(mode)?,
            REFS => self.format_refs(mode),
            SUBJECT => self.format_subject(mode)?,
            AUTHOR => self.format_author(mode),
            AUTHOR_EMAIL => self.format_author_email(mode),
            AUTHOR_DATE => self.format_author_date(mode),
            AUTHOR_DATE_SHORT => self.format_author_date_short(mode),
            AUTHOR_DATE_RELATIVE => self.format_author_date_relative(mode),
            COMMITTER => self.format_committer(mode),
            COMMITTER_EMAIL => self.format_committer_email(mode),
            COMMITTER_DATE => self.format_committer_date(mode),
            COMMITTER_DATE_SHORT => self.format_committer_date_short(mode),
            COMMITTER_DATE_RELATIVE => self.format_committer_date_relative(mode),
            BODY => self.format_body(mode)?,
            BODY_RAW => self.format_body_raw(mode)?,
            x => return Err(format!("No commit field at index {}", x)),
        }
        Ok(())
    }

    fn add_line(&mut self) {
        if !self.out.is_empty() {
            add_line(self.lines, self.out, self.wrapping);
        }
    }

    pub fn finalize_tail(&mut self) {
        self.add_line();
    }

    fn format_hash(&mut self, mode: usize) {
        self.handle_mode(mode, true);
        let id = self.commit.id();
        if let Some(color) = self.hash_color {
            self.out.push_str(&id.to_string().fixed(color).to_string());
        } else {
            self.out.push_str(&id.to_string());
        }
    }

    fn format_hash_abbrev(&mut self, mode: usize) {
        self.handle_mode(mode, true);
        let id = self.commit.id().to_string();
        let s = &id[..7];
        if let Some(color) = self.hash_color {
            self.out.push_str(&s.fixed(color).to_string());
        } else {
            self.out.push_str(s);
        }
    }

    fn format_parent_hashes(&mut self, mode: usize) -> Result<(), String> {
        self.handle_mode(mode, true);
        for i in 0..self.commit.parent_count() {
            self.out
                .push_str(&self.commit.parent_id(i).unwrap().to_string());
            if i < self.commit.parent_count() - 1 {
                self.out.push(' ');
            }
        }
        Ok(())
    }

    fn format_parent_hashes_abbrev(&mut self, mode: usize) -> Result<(), String> {
        self.handle_mode(mode, true);
        for i in 0..self.commit.parent_count() {
            let parent_id = self.commit.parent_id(i).map_err(|err| err.to_string())?;
            self.out.push_str(&parent_id.to_string()[..7]);
            if i < self.commit.parent_count() - 1 {
                self.out.push(' ');
            }
        }
        Ok(())
    }

    fn format_refs(&mut self, mode: usize) {
        self.handle_mode(mode, !self.branches.is_empty());
        self.out.push_str(self.branches);
    }

    fn format_subject(&mut self, mode: usize) -> Result<(), String> {
        let summary = self
            .commit
            .summary()
            .map_err(|err| err.to_string())?
            .unwrap_or("");
        self.handle_mode(mode, !summary.is_empty());
        self.out.push_str(summary);
        Ok(())
    }

    fn format_author(&mut self, mode: usize) {
        self.handle_mode(mode, true);
        self.out.push_str(self.commit.author().name().unwrap_or(""));
    }

    fn format_author_email(&mut self, mode: usize) {
        self.handle_mode(mode, true);
        self.out
            .push_str(self.commit.author().email().unwrap_or(""));
    }

    fn format_author_date(&mut self, mode: usize) {
        self.handle_mode(mode, true);
        self.out.push_str(&format_date(
            self.commit.author().when(),
            "%a %b %e %H:%M:%S %Y %z",
        ));
    }

    fn format_author_date_short(&mut self, mode: usize) {
        self.handle_mode(mode, true);
        self.out
            .push_str(&format_date(self.commit.author().when(), "%F"));
    }

    fn format_author_date_relative(&mut self, mode: usize) {
        self.handle_mode(mode, true);
        self.out
            .push_str(&format_relative_time(self.commit.author().when()));
    }

    fn format_committer(&mut self, mode: usize) {
        self.handle_mode(mode, true);
        self.out
            .push_str(self.commit.committer().name().unwrap_or(""));
    }

    fn format_committer_email(&mut self, mode: usize) {
        self.handle_mode(mode, true);
        self.out
            .push_str(self.commit.committer().email().unwrap_or(""));
    }

    fn format_committer_date(&mut self, mode: usize) {
        self.handle_mode(mode, true);
        self.out.push_str(&format_date(
            self.commit.committer().when(),
            "%a %b %e %H:%M:%S %Y %z",
        ));
    }

    fn format_committer_date_short(&mut self, mode: usize) {
        self.handle_mode(mode, true);
        self.out
            .push_str(&format_date(self.commit.committer().when(), "%F"));
    }

    fn format_committer_date_relative(&mut self, mode: usize) {
        self.handle_mode(mode, true);
        self.out
            .push_str(&format_relative_time(self.commit.committer().when()));
    }

    fn format_body(&mut self, mode: usize) -> Result<(), String> {
        let message = self
            .commit
            .message()
            .unwrap_or("")
            .lines()
            .collect::<Vec<&str>>();
        let num_parts = message.len();
        self.handle_mode(mode, num_parts > 2);
        for (cnt, line) in message.iter().enumerate() {
            if cnt > 1 && (cnt < num_parts - 1 || !line.is_empty()) {
                self.out.push_str(line);
                self.add_line();
            }
        }
        Ok(())
    }

    fn format_body_raw(&mut self, mode: usize) -> Result<(), String> {
        let message = self
            .commit
            .message()
            .unwrap_or("")
            .lines()
            .collect::<Vec<&str>>();
        let num_parts = message.len();
        self.handle_mode(mode, !message.is_empty());
        for (cnt, line) in message.iter().enumerate() {
            if cnt < num_parts - 1 || !line.is_empty() {
                self.out.push_str(line);
                self.add_line();
            }
        }
        Ok(())
    }
}

/// Format a commit for `CommitFormat::OneLine`.
pub fn format_oneline(
    commit: &Commit,
    branches: String,
    wrapping: &Option<Options>,
    hash_color: Option<u8>,
) -> Vec<String> {
    let mut out = String::new();
    let id = commit.id();
    if let Some(color) = hash_color {
        write!(out, "{}", id.to_string()[..7].fixed(color))
    } else {
        write!(out, "{}", &id.to_string()[..7])
    }
    .unwrap();

    let summary = commit.summary().unwrap_or(None).unwrap_or("");
    write!(out, "{} {}", branches, summary).unwrap();

    if let Some(wrap) = wrapping {
        textwrap::fill(&out, wrap)
            .lines()
            .map(|str| str.to_string())
            .collect()
    } else {
        vec![out]
    }
}

/// Format a commit for `CommitFormat::TableLine`.
/// Align in a table, wrapping both the summary line
/// and branch/tag labels
#[allow(clippy::too_many_arguments)]
pub fn format_tableline(
    commit: &Commit,
    branches: String,
    wrapping: &Option<Options>,
    branch_color: Option<u8>,
    custom_wrapping: &[usize],
    max_summary_len: usize,
) -> Vec<String> {
    // We use the first custom_wrapping as the branch width
    let branch_width = custom_wrapping[0];

    // Summary width - reminder, if not specifically set
    // wrapping.width is (terminal width - graph width - 4)
    let mut summary_width = wrapping
        .as_ref()
        .map_or(1000, |w| w.width - branch_width - 19); // 19 is for hash, date and 2 spaces

    let mut cols: Vec<String> = vec![];
    let mut widths: Vec<usize> = vec![];

    let id = commit.id();
    if let Some(color) = branch_color {
        cols.push(format!("{}", id.to_string()[..7].fixed(color)))
    } else {
        cols.push(id.to_string()[..7].to_string())
    }
    widths.push(7);

    // show author date if we have space
    if summary_width > 40 {
        let authr_sh_date = format_date(commit.author().when(), "%Y-%m-%d");
        if branch_color.is_some() {
            cols.push(format!("{}", authr_sh_date.fixed(6)));
        } else {
            cols.push(authr_sh_date.to_string());
        }
        widths.push(10);
    } else {
        summary_width += 11;
    }

    cols.push(commit.summary().unwrap_or(None).unwrap_or("").to_string());
    widths.push(min(max_summary_len, summary_width)); // shrink width to max_summary_len

    cols.push(branches);
    widths.push(branch_width);
    assert_eq!(cols.len(), widths.len());

    // trim and get str's
    let trimmed_cols = cols.iter().map(|s| s.trim()).collect();
    table_wrap(&trimmed_cols, &widths)
}

/// Wrap the columns and transpose into rows
fn table_wrap(cols: &Vec<&str>, widths: &Vec<usize>) -> Vec<String> {
    let mut max_lines = 0usize;
    let iter = zip(cols, widths);
    let wrapped_cols: Vec<_> = iter
        .map(|(&col, &width)| {
            let wrapped_col = wrap_ansi(col, width);
            max_lines = max(max_lines, wrapped_col.len());
            (wrapped_col, width)
        })
        .collect();

    let mut result: Vec<String> = Vec::with_capacity(max_lines);

    for row_idx in 0..max_lines {
        let mut row: Vec<String> = Vec::with_capacity(wrapped_cols.len());
        for (v, w) in &wrapped_cols {
            match v.get(row_idx) {
                Some(s) => row.push(format!("{: <width$}", s, width = w)),
                None => row.push(format!("{: <width$}", "", width = w)),
            }
        }
        result.push(row.join(" "));
    }
    result
}

/// Retains the current ansi color escape code when wrapping text
/// * insert current code on subsequent lines, iff that line doesn't start with a new code
/// * adds a reset at the end if not already present
/// * returns existing line if no codes
fn wrap_ansi(text: &str, width: usize) -> Vec<String> {
    let ansi_regex = Regex::new(r"\x1B(?:[@-Z\\-_]|\[[0-?]*[ -/]*[@-~])").unwrap();
    // remove ascii escape codes to get visible width
    let visible_width = ansi_regex.replace_all(text, "").chars().count();

    // return early if we don't need to wrap
    if width == 0 || visible_width <= width {
        return vec![text.to_owned()];
    }

    const RESET: &str = "\x1b[0m";
    const ESC: &str = "\x1b";

    let mut active_code = "";
    let mut out: Vec<String> = vec![];
    for s in &textwrap::wrap(text, width) {
        let maybe_code = ansi_regex.find_iter(s).map(|m| m.as_str()).last();
        let mod_s: String;
        if let Some(next_code) = maybe_code {
            if next_code == RESET {
                mod_s = format!("{}{}", active_code, s);
                active_code = "";
            } else {
                let pref = if s.starts_with(ESC) { "" } else { active_code };
                let suff = if s.ends_with(RESET) { "" } else { RESET };
                mod_s = format!("{}{}{}", pref, s, suff);
                active_code = next_code;
            };
        } else if active_code.is_empty() {
            mod_s = s.to_string()
        } else {
            mod_s = format!("{}{}{}", active_code, s, RESET)
        }
        out.push(mod_s);
    }
    out
}

/// Format commit metadata as a multiline string.
#[allow(clippy::too_many_arguments)]
pub fn format_commit_metadata(
    commit: &Commit,
    branches: String,
    wrapping: &Option<Options>,
    hash_color: Option<u8>,
    format: &CommitFormat,
    branch_color: Option<u8>,
    custom_wrapping: &[usize],
    max_summary_len: usize,
) -> Result<Vec<String>, String> {
    match format {
        CommitFormat::OneLine => return Ok(format_oneline(commit, branches, wrapping, hash_color)),
        CommitFormat::TableLine => {
            return Ok(format_tableline(
                commit,
                branches,
                wrapping,
                branch_color,
                custom_wrapping,
                max_summary_len,
            ))
        }
        CommitFormat::Format(format) => {
            return format_commit(format, commit, branches, wrapping, hash_color)
        }
        _ => {}
    }

    let mut out_vec = vec![];
    let mut out = String::new();

    let id = commit.id();
    if let Some(color) = hash_color {
        write!(out, "commit {}", id.to_string().fixed(color))
    } else {
        write!(out, "commit {}", id)
    }
    .map_err(|err| err.to_string())?;

    write!(out, "{}", branches).map_err(|err| err.to_string())?;
    append_wrapped(&mut out_vec, out, wrapping);

    if commit.parent_count() > 1 {
        out = String::new();
        write!(
            out,
            "Merge: {} {}",
            &commit.parent_id(0).unwrap().to_string()[..7],
            &commit.parent_id(1).unwrap().to_string()[..7]
        )
        .map_err(|err| err.to_string())?;
        append_wrapped(&mut out_vec, out, wrapping);
    }

    out = String::new();
    write!(
        out,
        "Author: {} <{}>",
        commit.author().name().unwrap_or(""),
        commit.author().email().unwrap_or("")
    )
    .map_err(|err| err.to_string())?;
    append_wrapped(&mut out_vec, out, wrapping);

    if format > &CommitFormat::Medium {
        out = String::new();
        write!(
            out,
            "Commit: {} <{}>",
            commit.committer().name().unwrap_or(""),
            commit.committer().email().unwrap_or("")
        )
        .map_err(|err| err.to_string())?;
        append_wrapped(&mut out_vec, out, wrapping);
    }

    if format > &CommitFormat::Short {
        out = String::new();
        write!(
            out,
            "Date:   {}",
            format_date(commit.author().when(), "%a %b %e %H:%M:%S %Y %z")
        )
        .map_err(|err| err.to_string())?;
        append_wrapped(&mut out_vec, out, wrapping);
    }

    if format == &CommitFormat::Short {
        out_vec.push("".to_string());
        append_wrapped(
            &mut out_vec,
            format!("    {}", commit.summary().unwrap_or(None).unwrap_or("")),
            wrapping,
        );
        out_vec.push("".to_string());
    } else {
        out_vec.push("".to_string());
        let mut add_line = true;
        for line in commit.message().unwrap_or("").lines() {
            if line.is_empty() {
                out_vec.push(line.to_string());
            } else {
                append_wrapped(&mut out_vec, format!("    {}", line), wrapping);
            }
            add_line = !line.trim().is_empty();
        }
        if add_line {
            out_vec.push("".to_string());
        }
    }

    Ok(out_vec)
}

pub fn format_date(time: Time, format: &str) -> String {
    let offset = FixedOffset::east_opt(time.offset_minutes() * 60).expect("Invalid offset minutes");
    let date = offset
        .timestamp_opt(time.seconds(), 0)
        .single()
        .expect("Invalid timestamp, maybe a fold or gap in local time");
    date.format(format).to_string()
}

/// Format a time as a relative time string (e.g., "21 hours ago", "4 days ago")
pub fn format_relative_time(time: Time) -> String {
    let offset = FixedOffset::east_opt(time.offset_minutes() * 60).expect("Invalid offset minutes");
    let commit_time = Local::from_offset(&offset)
        .timestamp_opt(time.seconds(), 0)
        .single()
        .expect("Invalid timestamp");
    let now = Local::now();
    let duration = now.signed_duration_since(commit_time);

    let seconds = duration.num_seconds();
    let minutes = duration.num_minutes();
    let hours = duration.num_hours();
    let days = duration.num_hours() / 24;
    let weeks = days / 7;
    let months = days / 30;
    let years = days / 365;

    if seconds < 60 {
        format!("{} seconds ago", seconds)
    } else if minutes < 60 {
        format!("{} minutes ago", minutes)
    } else if hours < 24 {
        format!("{} hours ago", hours)
    } else if days < 7 {
        format!("{} days ago", days)
    } else if weeks < 4 {
        format!("{} weeks ago", weeks)
    } else if months < 12 {
        format!("{} months ago", months)
    } else {
        format!("{} years ago", years)
    }
}

fn append_wrapped(vec: &mut Vec<String>, str: String, wrapping: &Option<Options>) {
    if str.is_empty() {
        vec.push(str);
    } else if let Some(wrap) = wrapping {
        vec.extend(
            textwrap::fill(&str, wrap)
                .lines()
                .map(|str| str.to_string()),
        )
    } else {
        vec.push(str);
    }
}

fn add_line(lines: &mut Vec<String>, line: &mut String, wrapping: &Option<Options>) {
    let mut temp = String::new();
    std::mem::swap(&mut temp, line);
    append_wrapped(lines, temp, wrapping);
}

fn remove_empty_lines(lines: &mut Vec<String>, mut line: String) -> String {
    while !lines.is_empty() && lines.last().unwrap().is_empty() {
        line = lines.remove(lines.len() - 1);
    }
    if !lines.is_empty() {
        line = lines.remove(lines.len() - 1);
    }
    line
}
