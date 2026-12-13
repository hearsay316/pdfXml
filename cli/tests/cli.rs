//! 命令行工具的集成测试：把程序真的跑起来，看它的退出码、打印的文字和写出的文件。
//!
//! 这里只查命令行自己负责的事：参数、日志、提示和摘要。
//! XFDF 和 PDF 怎么转换是库的事，测试在仓库根目录的 `tests/` 里。

use std::fs;
use std::path::Path;
use std::process::Command;
use tempfile::TempDir;

// cargo 给集成测试准备的命令行程序
const PDFXML: &str = env!("CARGO_BIN_EXE_pdfxml");
const SKIPPED_PDF: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../examples/skipped-annotations.pdf"
);
const SAMPLE_XFDF: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../examples/sample.xfdf");

struct Output {
    success: bool,
    stdout: String,
    // 标准错误的原样内容：日志，出错时还有报错和调用栈
    stderr: String,
    // 日志的每一行，去掉了开头的时间戳。时间戳每次都不一样，比较时要看的是级别、来源和内容
    logs: Vec<String>,
}

// 跑一遍 pdfxml。外面环境里的 `RUST_LOG` 会让每次运行的日志都不一样，先去掉，再按参数设。
fn pdfxml(arguments: &[&str], rust_log: Option<&str>) -> Output {
    let mut command = Command::new(PDFXML);
    command.args(arguments).env_remove("RUST_LOG");
    if let Some(value) = rust_log {
        command.env("RUST_LOG", value);
    }
    let output = command.output().expect("应该能把 pdfxml 跑起来");
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    let logs = stderr
        .lines()
        // 日志行的样子是 `[2026-12-13T09:38:43Z WARN  pdfxml::report] 内容`。方括号里先是时间戳，
        // 后面才是级别和来源，所以只去掉开头的方括号和时间戳
        .filter_map(|line| line.strip_prefix('[').and_then(|rest| rest.split_once(' ')))
        .map(|(_, rest)| rest.to_string())
        .collect();
    Output {
        success: output.status.success(),
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr,
        logs,
    }
}

fn read_skipped_sample(output: &Path, rust_log: Option<&str>) -> Output {
    pdfxml(
        &[
            "--from-pdf",
            "-i",
            SKIPPED_PDF,
            "-o",
            &output.display().to_string(),
        ],
        rust_log,
    )
}

#[test]
fn each_skipped_annotation_is_reported_once() {
    let work = TempDir::new().unwrap();
    let output = work.path().join("out.xfdf");
    let run = read_skipped_sample(&output, None);

    assert!(run.success, "{}", run.stderr);
    let expected = [
        format!("INFO  pdfxml::run] 开始从 PDF 导出 XFDF: {SKIPPED_PDF:?}"),
        "INFO  pdfxml::run] 读取完成，发现 1 条注释".to_string(),
        "WARN  pdfxml::report] 跳过第 1 页的 Redact 注释 \"secret\": 不支持的注释类型: Redact"
            .to_string(),
        "WARN  pdfxml::report] 跳过第 1 页的 Widget 注释: 不支持的注释类型: Widget".to_string(),
        "WARN  pdfxml::report] 跳过第 2 页的 Circle 注释: PDF 处理错误: 字段 \"IC\" 不是数组: \
         object has wrong type; expected type Array but found type Integer"
            .to_string(),
        format!("INFO  pdfxml::run] 导出成功，输出文件: {output:?}"),
    ];
    assert_eq!(run.logs, expected, "{}", run.stderr);
    assert_eq!(
        run.stdout,
        format!(
            "XFDF 已成功导出到: {}\n\n导出摘要:\n  - 注释总数: 1\n  - 跳过: 3 条（不支持的类型或读不了的字段，见上方警告）\n",
            output.display()
        )
    );
    let xfdf = fs::read_to_string(&output).unwrap();
    assert!(
        xfdf.contains("<text"),
        "读出来的注释应该写进了 XFDF：{xfdf}"
    );
}

#[test]
fn rust_log_decides_what_is_logged() {
    let work = TempDir::new().unwrap();

    // 日志全关：一行日志都没有，摘要照样打印
    let quiet = read_skipped_sample(&work.path().join("quiet.xfdf"), Some("off"));
    assert!(quiet.success, "{}", quiet.stderr);
    assert_eq!(quiet.stderr, "");
    assert!(
        quiet.stdout.starts_with("XFDF 已成功导出到: "),
        "{}",
        quiet.stdout
    );

    // 只要警告：没有 INFO，跳过的注释照样列出来
    let warnings = read_skipped_sample(&work.path().join("warnings.xfdf"), Some("warn"));
    assert!(warnings.success, "{}", warnings.stderr);
    assert!(
        warnings.logs.iter().all(|line| line.starts_with("WARN ")),
        "{:?}",
        warnings.logs
    );
    assert_eq!(
        warnings
            .logs
            .iter()
            .filter(|line| line.contains("跳过第"))
            .count(),
        3
    );
}

#[test]
fn logs_of_the_pdf_library_are_shown_only_when_asked_for() {
    let work = TempDir::new().unwrap();
    let pdf = work.path().join("unreadable-object.pdf");
    fs::write(&pdf, pdf_with_an_unreadable_object()).unwrap();
    let run = |rust_log: Option<&str>| {
        pdfxml(
            &[
                "--from-pdf",
                "-i",
                &pdf.display().to_string(),
                "-o",
                &work.path().join("out.xfdf").display().to_string(),
            ],
            rust_log,
        )
    };

    // 默认不打印 lopdf 的日志。那条读不了的对象和注释无关，pdfxml 自己读得出来
    let default = run(None);
    assert!(default.success, "{}", default.stderr);
    assert!(
        default.stdout.contains("  - 注释总数: 1\n"),
        "{}",
        default.stdout
    );
    assert!(
        default.logs.iter().all(|line| !line.contains("lopdf")),
        "{:?}",
        default.logs
    );

    // 要看的时候能看到
    let asked_for = run(Some("lopdf=error"));
    assert!(asked_for.success, "{}", asked_for.stderr);
    assert!(
        asked_for
            .logs
            .iter()
            .any(|line| line.starts_with("ERROR lopdf::reader] Object load error at offset ")),
        "{:?}",
        asked_for.logs
    );
    assert_eq!(asked_for.stdout, default.stdout);
}

#[test]
fn summary_lists_annotation_types_in_name_order() {
    let work = TempDir::new().unwrap();
    let run = pdfxml(
        &[
            "-i",
            SAMPLE_XFDF,
            "-o",
            &work.path().join("out.pdf").display().to_string(),
        ],
        None,
    );

    assert!(run.success, "{}", run.stderr);
    let types: Vec<&str> = run
        .stdout
        .lines()
        .filter(|line| {
            line.starts_with("  - ") && line.ends_with(" 条") && !line.contains("注释总数")
        })
        .collect();
    assert_eq!(types.len(), 12, "{}", run.stdout);
    assert!(
        types.windows(2).all(|pair| pair[0] < pair[1]),
        "类型应该按名字排好：{types:?}"
    );
}

#[test]
fn without_output_the_file_goes_next_to_the_input() {
    let work = TempDir::new().unwrap();
    let input = work.path().join("skipped-annotations.pdf");
    fs::copy(SKIPPED_PDF, &input).unwrap();

    let run = pdfxml(&["--from-pdf", "-i", &input.display().to_string()], None);

    assert!(run.success, "{}", run.stderr);
    assert!(work.path().join("skipped-annotations.xfdf").is_file());
    assert_eq!(
        fs::read(&input).unwrap(),
        fs::read(SKIPPED_PDF).unwrap(),
        "输入文件不该被改动"
    );
}

#[test]
fn errors_name_the_file_and_the_current_directory() {
    let missing = pdfxml(&["-i", "no-such-file.xfdf"], None);
    assert!(!missing.success);
    assert_eq!(missing.stdout, "");
    assert!(
        missing
            .stderr
            .contains("Error: 输入文件不存在: \"no-such-file.xfdf\"（当前目录: "),
        "{}",
        missing.stderr
    );

    let work = TempDir::new().unwrap();
    let unwritable = work.path().join("no-such-dir").join("out.xfdf");
    let not_written = read_skipped_sample(&unwritable, None);
    assert!(!not_written.success);
    assert!(
        not_written.stderr.contains(&format!(
            "Error: 写入 XFDF 文件失败: {}\n",
            unwritable.display()
        )),
        "{}",
        not_written.stderr
    );
    assert!(!unwritable.exists());
}

#[test]
fn strict_cannot_be_combined_with_from_pdf() {
    let work = TempDir::new().unwrap();
    let output = work.path().join("out.xfdf");
    let run = pdfxml(
        &[
            "--from-pdf",
            "-i",
            SKIPPED_PDF,
            "--strict",
            "-o",
            &output.display().to_string(),
        ],
        None,
    );

    assert!(!run.success);
    assert!(run.stderr.contains("cannot be used with"), "{}", run.stderr);
    assert!(!output.exists());
}

#[test]
fn help_and_version_need_no_input() {
    let version = pdfxml(&["--version"], None);
    assert!(version.success);
    assert_eq!(
        version.stdout,
        concat!("pdfxml ", env!("CARGO_PKG_VERSION"), "\n")
    );

    let help = pdfxml(&["--help"], None);
    assert!(help.success, "{}", help.stderr);
    for option in [
        "-i, --input <FILE>",
        "-o, --output <FILE>",
        "-t, --target-pdf <FILE>",
        "--from-pdf",
        "--link-pages <one|zero>",
        "--strict",
        "-v, --verbose",
    ] {
        assert!(
            help.stdout.contains(option),
            "--help 里应该有 {option}：{}",
            help.stdout
        );
    }
}

// 一份最小的 PDF，一页，页上有一条便签。交叉引用表里多出一项，指向一段不是对象的内容。
// 读它的库（lopdf）会为这一项记一条错误日志。pdfxml 不理会这一项，注释读得出来。
fn pdf_with_an_unreadable_object() -> Vec<u8> {
    let bodies: [&[u8]; 4] = [
        b"<< /Type /Catalog /Pages 2 0 R >>",
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 200] /Annots [4 0 R] >>",
        b"<< /Type /Annot /Subtype /Text /Rect [10 10 90 30] /Contents (note) >>",
    ];
    let mut bytes = b"%PDF-1.7\n".to_vec();
    let mut offsets = vec![0];
    for (number, body) in bodies.iter().enumerate() {
        offsets.push(bytes.len());
        bytes.extend_from_slice(
            format!(
                "{} 0 obj\n{}\nendobj\n",
                number + 1,
                String::from_utf8_lossy(body)
            )
            .as_bytes(),
        );
    }
    let unreadable = bytes.len();
    bytes.extend_from_slice(b"garbage that is not an object\n");

    let cross_reference = bytes.len();
    let mut table = String::from("xref\n0 5\n0000000000 65535 f \n");
    for offset in &offsets[1..] {
        table.push_str(&format!("{offset:010} 00000 n \n"));
    }
    table.push_str(&format!("9 1\n{unreadable:010} 00000 n \n"));
    table.push_str(&format!(
        "trailer\n<< /Size 10 /Root 1 0 R >>\nstartxref\n{cross_reference}\n%%EOF\n"
    ));
    bytes.extend_from_slice(table.as_bytes());
    bytes
}
