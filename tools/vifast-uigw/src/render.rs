// SPDX-License-Identifier: MIT OR Apache-2.0
//! **G5 (lát đầu)** — renderer "native" không dùng browser: cùng cây **Semantic UI v1** nhưng vẽ ra
//! **SVG** (vector), để chứng minh protocol đủ cho một renderer khác hẳn DOM.
//!
//! Vì sao SVG trước: không cần font raster, không thêm phụ thuộc, kiểm được bằng mắt và bằng test
//! (đếm khung/có nhãn). Renderer raster trên `gpusrv` sau này dùng **đúng** dữ liệu này.

use vifast_ui_proto::{Node, Role, Value};

const WIDTH: u32 = 960;
const HEIGHT: u32 = 640;
const PAD: u32 = 16;
const HEADER: u32 = 28;
const LINE: u32 = 18;
const FONT: u32 = 14;

/// Thoát ký tự XML (đủ cho nhãn/nội dung người dùng).
fn esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c => out.push(c),
        }
    }
    out
}

/// Bọc text thành các dòng ≤ `cols` ký tự (cắt theo ký tự, đủ cho renderer demo).
/// `cols == 0` được kẹp về 1 (mỗi dòng một ký tự); `max_lines == 0` trả về rỗng.
fn wrap(text: &str, cols: usize, max_lines: usize) -> Vec<String> {
    if max_lines == 0 {
        return Vec::new();
    }
    let cols = cols.max(1);
    let mut lines = Vec::new();
    for raw in text.lines() {
        let mut cur = String::new();
        let mut chars = 0usize;
        for ch in raw.chars() {
            if ch == '\r' {
                continue;
            }
            if chars >= cols {
                lines.push(std::mem::take(&mut cur));
                if lines.len() >= max_lines {
                    return lines;
                }
                chars = 0;
            }
            cur.push(ch);
            chars += 1;
        }
        lines.push(cur);
        if lines.len() >= max_lines {
            return lines;
        }
    }
    lines
}

fn role_color(role: Role) -> &'static str {
    match role {
        Role::Terminal => "#9be49b",
        Role::List | Role::ListItem => "#e6d38a",
        Role::Label | Role::TextField => "#9ecbff",
        Role::Button => "#f0a0a0",
        _ => "#d0d0d0",
    }
}

fn value_text(value: &Value) -> String {
    match value {
        Value::Text(t) => t.clone(),
        Value::Int(i) => i.to_string(),
        Value::Bool(b) => b.to_string(),
        Value::None => String::new(),
    }
}

/// Vẽ cây ngữ nghĩa ra SVG. `windows` là các nút `Role::Window` (chia cột đều nhau).
pub fn render_svg(nodes: &[Node], title: &str) -> String {
    let windows: Vec<&Node> = nodes.iter().filter(|n| n.role == Role::Window).collect();
    let cols = u32::try_from(windows.len().max(1)).unwrap_or(u32::MAX);
    let gap = PAD.saturating_mul(cols.saturating_add(1));
    let col_w = WIDTH.saturating_sub(gap) / cols;
    let mut svg = String::new();
    svg.push_str(&format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{WIDTH}\" height=\"{HEIGHT}\" \
         font-family=\"ui-monospace,Menlo,monospace\" font-size=\"{FONT}\">\n"
    ));
    svg.push_str(&format!(
        "<rect width=\"{WIDTH}\" height=\"{HEIGHT}\" fill=\"#11151c\"/>\n<title>{}</title>\n",
        esc(title)
    ));

    for (i, win) in windows.iter().enumerate() {
        let x = PAD + i as u32 * (col_w + PAD);
        svg.push_str(&format!(
            "<defs><clipPath id=\"w{i}\"><rect x=\"{x}\" y=\"{PAD}\" width=\"{col_w}\" \
             height=\"{}\" rx=\"8\"/></clipPath></defs>\n",
            HEIGHT - PAD * 2
        ));
        svg.push_str(&format!(
            "<rect x=\"{x}\" y=\"{PAD}\" width=\"{col_w}\" height=\"{}\" fill=\"#1b2230\" \
             stroke=\"#3a4a63\" rx=\"8\"/>\n",
            HEIGHT - PAD * 2
        ));
        svg.push_str(&format!("<g clip-path=\"url(#w{i})\">\n"));
        svg.push_str(&format!(
            "<text x=\"{}\" y=\"{}\" fill=\"#ffffff\" font-weight=\"bold\">{}</text>\n",
            x + 10,
            PAD + 20,
            esc(win.label.as_deref().unwrap_or("Window"))
        ));
        let mut y = PAD + HEADER + LINE;
        for child_id in &win.children {
            let Some(child) = nodes.iter().find(|n| n.id == *child_id) else {
                continue;
            };
            render_node(
                nodes,
                child,
                x + 10,
                col_w.saturating_sub(20),
                &mut y,
                PAD + HEADER,
                &mut svg,
            );
        }
        svg.push_str("</g>\n");
    }
    svg.push_str("</svg>\n");
    svg
}

fn render_node(
    nodes: &[Node],
    node: &Node,
    x: u32,
    width: u32,
    y: &mut u32,
    top: u32,
    svg: &mut String,
) {
    if *y > HEIGHT - PAD - LINE {
        return;
    }
    let color = role_color(node.role);
    match node.role {
        Role::Terminal => {
            let text = value_text(&node.value);
            for line in wrap(&text, (width / (FONT / 2).max(1)) as usize, 20) {
                svg.push_str(&format!(
                    "<text x=\"{x}\" y=\"{}\" fill=\"{color}\" xml:space=\"preserve\">{}</text>\n",
                    *y,
                    esc(&line)
                ));
                *y += LINE;
            }
            *y += LINE / 2;
        }
        Role::List => {
            let label = node.label.clone().unwrap_or_else(|| String::from("/"));
            svg.push_str(&format!(
                "<text x=\"{x}\" y=\"{}\" fill=\"#8ab4f8\">📁 {}</text>\n",
                *y,
                esc(&label)
            ));
            *y += LINE;
            for child_id in &node.children {
                if let Some(child) = nodes.iter().find(|n| n.id == *child_id) {
                    render_node(nodes, child, x + 12, width.saturating_sub(12), y, top, svg);
                }
            }
        }
        Role::ListItem => {
            let label = node.label.clone().unwrap_or_default();
            let value = value_text(&node.value);
            let suffix = if value.is_empty() {
                String::new()
            } else {
                format!("  ({value})")
            };
            svg.push_str(&format!(
                "<text x=\"{x}\" y=\"{}\" fill=\"{color}\">• {}{}</text>\n",
                *y,
                esc(&label),
                esc(&suffix)
            ));
            *y += LINE;
        }
        Role::Label | Role::TextField | Role::Button => {
            let label = node.label.clone().unwrap_or_default();
            let value = value_text(&node.value);
            svg.push_str(&format!(
                "<text x=\"{x}\" y=\"{}\" fill=\"{color}\">{}{}</text>\n",
                *y,
                esc(&label),
                if value.is_empty() {
                    String::new()
                } else {
                    format!(": {}", esc(&value))
                }
            ));
            *y += LINE;
        }
        _ => {
            let label = node.label.clone().unwrap_or_default();
            let text = format!("{:?} {}", node.role, label);
            svg.push_str(&format!(
                "<text x=\"{x}\" y=\"{}\" fill=\"{color}\">{}</text>\n",
                *y,
                esc(text.trim_end())
            ));
            *y += LINE;
        }
    }
    if *y < top {
        *y = top;
    }
}

#[cfg(test)]
mod tests {
    use super::wrap;

    #[test]
    fn wrap_giu_hanh_vi_thuong() {
        assert_eq!(wrap("abcdef", 3, 10), vec!["abc", "def"]);
        assert_eq!(wrap("abcdef", 2, 2), vec!["ab", "cd"]);
        assert_eq!(wrap("a\n\nb", 5, 10), vec!["a", "", "b"]);
        assert_eq!(wrap("abc", 3, 10), vec!["abc"]);
    }

    #[test]
    fn wrap_chuoi_rong_la_rong() {
        assert!(wrap("", 5, 5).is_empty());
        assert!(wrap("", 0, 0).is_empty());
    }

    #[test]
    fn wrap_cols_0_kep_thanh_1_ky_tu_moi_dong() {
        assert_eq!(wrap("abc", 0, 10), vec!["a", "b", "c"]);
    }

    #[test]
    fn wrap_max_lines_0_la_rong() {
        assert!(wrap("abc", 5, 0).is_empty());
        assert!(wrap("", 5, 0).is_empty());
    }

    #[test]
    fn wrap_bo_cr_va_xu_ly_crlf() {
        assert_eq!(wrap("a\rb", 5, 5), vec!["ab"]);
        assert_eq!(wrap("abc\r\ndef", 5, 5), vec!["abc", "def"]);
        assert_eq!(wrap("\r\r", 5, 5), vec![""]);
    }
}
