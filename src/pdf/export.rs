//! 两条导出流程：新建一个 PDF 来放注释，或者把注释追加到已有的 PDF 里。

use super::*;

impl PdfAnnotationExporter {
    /// 把 XFDF 注释导出到一个新的 PDF 文件。
    ///
    /// 不需要原来的 PDF。按 [`XfdfDocument::total_pages`] 新建同样多的空白页。页面大小是 A4，
    /// 或者 [`with_page_size`](Self::with_page_size) 设的值。
    /// 每页左上角带一行 `Annotations - Page N`。注释写成 PDF 的注释对象。
    /// `output_path` 已有文件时会被覆盖。
    ///
    /// 转换成 PDF 时做不到的事，不会写进去。例如表单字段、没实现的注释类型。
    /// 可以先用 [`XfdfDocument::pdf_conversion_warnings`] 查出来。
    ///
    /// # 错误
    ///
    /// 数据上的问题都在写文件之前检查出来，这类错误不会产生输出文件。常见的几种：
    ///
    /// - 页内链接指向的页在结果里不存在。新 PDF 的页数只按注释所在的页算。所以只有第 1 页有注释、
    ///   链接指向第 3 页的 XFDF 会失败。
    /// - 自由文本里有中文，但系统里找不到中文字体。库默认在 Windows、macOS、Linux 的常见位置找。
    ///   也可以用环境变量 `PDFXML_CJK_FONT` 指定字体文件。
    ///
    /// 写文件这一步本身出错（磁盘满、没有权限等）同样返回错误，但这时目标文件可能已经不完整。
    ///
    /// # 示例
    ///
    /// ```no_run
    /// use pdfxml::{PdfAnnotationExporter, XfdfDocument};
    ///
    /// let doc = XfdfDocument::parse(r#"<?xml version="1.0" encoding="UTF-8" ?>
    /// <xfdf xmlns="http://ns.adobe.com/xfdf/" xml:space="preserve">
    ///   <annots>
    ///     <text page="0" rect="100,700,250,730">Hello</text>
    ///   </annots>
    /// </xfdf>"#)?;
    ///
    /// let mut exporter = PdfAnnotationExporter::new();
    /// exporter.export_to_new_pdf(&doc, std::path::Path::new("output.pdf"))?;
    /// # Ok::<(), pdfxml::PdfXmlError>(())
    /// ```
    pub fn export_to_new_pdf(&mut self, xfdf_doc: &XfdfDocument, output_path: &Path) -> Result<()> {
        self.pending_link_destinations.clear();
        info!("创建新 PDF，共 {} 页", xfdf_doc.total_pages());

        let mut document = lopdf::Document::with_version("1.5");
        let font_name = "BFont";

        let mut font_dict = lopdf::Dictionary::new();
        font_dict.set("Type", lopdf::Object::Name(b"Font".to_vec()));
        font_dict.set("Subtype", lopdf::Object::Name(b"Type1".to_vec()));
        font_dict.set("BaseFont", lopdf::Object::Name(b"Helvetica".to_vec()));
        let font_id_ref = document.add_object(font_dict);

        let total_pages = xfdf_doc.total_pages();
        let mut page_ids = Vec::new();

        for page_num in 0..total_pages {
            info!("处理第 {} 页", page_num + 1);
            let page_annotations = xfdf_doc.get_annotations_for_page(page_num);
            let page_id = self.create_page(
                &mut document,
                font_name,
                font_id_ref,
                &page_annotations,
                page_num,
            )?;
            page_ids.push(page_id);
        }

        self.setup_document_structure(&mut document, &page_ids)?;

        self.resolve_pending_link_destinations(&mut document)?;
        document
            .save(output_path)
            .map_err(|e| PdfXmlError::PdfProcessing(format!("保存PDF失败: {}", e)))?;

        Ok(())
    }

    /// 把 XFDF 注释合并到一个已有 PDF 中。
    ///
    /// 保留原 PDF 的全部内容和已有注释，只把 XFDF 里的注释加进去，结果写到 `output_path`。
    /// `input_path` 只读不写，所以输出应当是另一个文件：写成同一路径时，保存中途出错会把原文件弄坏。
    ///
    /// - 原 PDF 已有的页：XFDF 里这一页的注释追加在页面原有注释的后面。
    /// - XFDF 的页码超出原 PDF 页数：在文档末尾补建空白页，放这些注释。页面大小是 A4，
    ///   或者 [`with_page_size`](Self::with_page_size) 设的值。注释不会悄悄丢掉。
    ///
    /// # 错误
    ///
    /// 和 [`export_to_new_pdf`](Self::export_to_new_pdf) 一样，数据上的问题都在写文件之前检查出来。
    /// 另外两种情况：原 PDF 打不开或结构读不了；页内链接指向的页在结果里不存在。
    ///
    /// # 示例
    ///
    /// ```no_run
    /// use pdfxml::{PdfAnnotationExporter, XfdfDocument};
    ///
    /// let doc = XfdfDocument::parse(r#"<?xml version="1.0" encoding="UTF-8" ?>
    /// <xfdf xmlns="http://ns.adobe.com/xfdf/" xml:space="preserve">
    ///   <annots>
    ///     <text page="0" rect="100,700,250,730">Hello</text>
    ///   </annots>
    /// </xfdf>"#)?;
    ///
    /// let mut exporter = PdfAnnotationExporter::new();
    /// exporter.export_to_existing_pdf(
    ///     &doc,
    ///     std::path::Path::new("input.pdf"),
    ///     std::path::Path::new("annotated.pdf"),
    /// )?;
    /// # Ok::<(), pdfxml::PdfXmlError>(())
    /// ```
    pub fn export_to_existing_pdf(
        &mut self,
        xfdf_doc: &XfdfDocument,
        input_path: &Path,
        output_path: &Path,
    ) -> Result<()> {
        // 先打开原 PDF，再决定每一页该追加什么；不像 `export_to_new_pdf` 那样从零建整份文档。
        self.pending_link_destinations.clear();
        info!("打开现有 PDF 并合并注释");

        let mut document = reader::load_document(input_path)?;

        let pages = document.get_pages();
        let existing_page_count = pages.len();
        let pages_root_id = Self::pages_root_id(&document)?;
        info!("原始 PDF 共 {} 页", existing_page_count);

        let mut font_dict = lopdf::Dictionary::new();
        font_dict.set("Type", lopdf::Object::Name(b"Font".to_vec()));
        font_dict.set("Subtype", lopdf::Object::Name(b"Type1".to_vec()));
        font_dict.set("BaseFont", lopdf::Object::Name(b"Helvetica".to_vec()));
        let font_id_ref = document.add_object(font_dict);

        // 先处理原 PDF 里已经存在的那些页：只追加注释，不新建页面。
        for page_num in 0..existing_page_count {
            let page_annotations = xfdf_doc.get_annotations_for_page(page_num);
            if page_annotations.is_empty() {
                continue;
            }

            let page_id = pages[&((page_num + 1) as u32)];
            self.add_annotations_to_page(&mut document, page_id, &page_annotations, font_id_ref)?;
            debug!(
                "向第 {} 页添加了 {} 条注释",
                page_num + 1,
                page_annotations.len()
            );
        }

        // 再处理 XFDF 里超出原 PDF 页数的注释：补出新页，否则这些注释会凭空消失。
        for page_num in existing_page_count..xfdf_doc.total_pages() {
            let page_annotations = xfdf_doc.get_annotations_for_page(page_num);
            let page_id = self.create_page(
                &mut document,
                "F1",
                font_id_ref,
                &page_annotations,
                page_num,
            )?;
            Self::attach_page_to_pages_root(&mut document, pages_root_id, page_id)?;
            debug!("为注释新增了第 {} 页", page_num + 1);
        }

        self.resolve_pending_link_destinations(&mut document)?;
        document
            .save(output_path)
            .map_err(|e| PdfXmlError::PdfProcessing(format!("保存PDF失败: {}", e)))?;

        Ok(())
    }
}
