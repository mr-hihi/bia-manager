use std::io::{Cursor, Read};

use zip::ZipArchive;

pub struct Sheet {
    pub name: String,
    cells: Vec<(String, String)>,
}

impl Sheet {
    pub fn cell(&self, reference: &str) -> &str {
        self.cells
            .iter()
            .find(|(cell_reference, _)| cell_reference == reference)
            .map_or("", |(_, value)| value.as_str())
    }

    pub fn row(&self, row: u32) -> Vec<&str> {
        self.cells
            .iter()
            .filter(|(reference, _)| row_of(reference) == row)
            .map(|(_, value)| value.as_str())
            .collect()
    }

    pub fn rows(&self) -> Vec<Vec<&str>> {
        let last_row = self
            .cells
            .iter()
            .map(|(reference, _)| row_of(reference))
            .max()
            .unwrap_or(0);
        (1..=last_row)
            .map(|row| self.row(row))
            .filter(|values| !values.is_empty())
            .collect()
    }
}

fn row_of(reference: &str) -> u32 {
    reference
        .trim_start_matches(|letter: char| letter.is_ascii_alphabetic())
        .parse()
        .unwrap_or(0)
}

pub fn read_workbook(bytes: &[u8]) -> Vec<Sheet> {
    let mut archive = ZipArchive::new(Cursor::new(bytes)).unwrap();
    let workbook = read_part(&mut archive, "xl/workbook.xml");
    let shared = read_shared_strings(&read_part(&mut archive, "xl/sharedStrings.xml"));
    find_attribute_values(&workbook, "<sheet ", "name")
        .into_iter()
        .enumerate()
        .map(|(index, name)| {
            let sheet_xml = read_part(
                &mut archive,
                &format!("xl/worksheets/sheet{}.xml", index + 1),
            );
            Sheet {
                name,
                cells: read_cells(&sheet_xml, &shared),
            }
        })
        .collect()
}

pub fn find_sheet<'a>(sheets: &'a [Sheet], name: &str) -> &'a Sheet {
    sheets.iter().find(|sheet| sheet.name == name).unwrap()
}

fn read_part(archive: &mut ZipArchive<Cursor<&[u8]>>, path: &str) -> String {
    let mut text = String::new();
    archive
        .by_name(path)
        .unwrap()
        .read_to_string(&mut text)
        .unwrap();
    text
}

fn read_shared_strings(xml: &str) -> Vec<String> {
    xml.split("<si>")
        .skip(1)
        .map(|item| {
            let item = item.split("</si>").next().unwrap_or("");
            item.split("<t")
                .skip(1)
                .filter_map(|piece| piece.split_once('>'))
                .map(|(_, rest)| unescape(rest.split("</t>").next().unwrap_or("")))
                .collect::<String>()
        })
        .collect()
}

fn read_cells(xml: &str, shared: &[String]) -> Vec<(String, String)> {
    xml.split("<c ")
        .skip(1)
        .filter_map(|cell| read_cell(cell, shared))
        .collect()
}

fn read_cell(cell: &str, shared: &[String]) -> Option<(String, String)> {
    let (start_tag, rest) = cell.split_once('>')?;
    if start_tag.ends_with('/') {
        return None;
    }
    let reference = find_attribute(start_tag, "r")?;
    let raw = rest.split("<v>").nth(1)?.split("</v>").next()?;
    let value = if start_tag.contains("t=\"s\"") {
        shared.get(raw.parse::<usize>().ok()?)?.clone()
    } else {
        unescape(raw)
    };
    Some((reference, value))
}

fn find_attribute_values(xml: &str, tag_start: &str, attribute: &str) -> Vec<String> {
    xml.split(tag_start)
        .skip(1)
        .filter_map(|tag| find_attribute(tag.split('>').next()?, attribute))
        .collect()
}

fn find_attribute(tag: &str, attribute: &str) -> Option<String> {
    let padded = format!(" {tag}");
    let needle = format!(" {attribute}=\"");
    let (_, after) = padded.split_once(&needle)?;
    Some(unescape(after.split('"').next()?))
}

fn unescape(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}
