//! 把从 PDF 读出来的数字写成 XFDF 用的字符串：坐标、顶点、墨迹的点。

use super::*;

impl PdfAnnotationExporter {
    // 把数字数组写成逗号分隔的字符串（`coords` 用的形式）。
    pub(in crate::pdf) fn numbers_to_csv(values: Vec<f64>) -> String {
        values
            .into_iter()
            .map(crate::xfdf::format_number)
            .collect::<Vec<_>>()
            .join(",")
    }

    // 把数字数组写成 XFDF 顶点的规范形式：`x,y x,y`，用空格分隔。
    pub(in crate::pdf) fn numbers_to_vertices(values: Vec<f64>) -> String {
        Self::numbers_to_pairs(&values, " ")
    }

    // 把数字两个一组写成 `x,y`，组之间用 `pair_separator` 分开。落单的最后一个数不写。
    pub(in crate::pdf) fn numbers_to_pairs(values: &[f64], pair_separator: &str) -> String {
        values
            .chunks(2)
            .filter(|chunk| chunk.len() == 2)
            .map(|chunk| {
                format!(
                    "{},{}",
                    crate::xfdf::format_number(chunk[0]),
                    crate::xfdf::format_number(chunk[1])
                )
            })
            .collect::<Vec<_>>()
            .join(pair_separator)
    }
}
