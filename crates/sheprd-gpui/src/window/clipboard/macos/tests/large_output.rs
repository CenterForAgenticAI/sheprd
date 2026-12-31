use super::*;

#[test]
fn large_image_output_arrives_before_the_deadline() -> crate::Result<()> {
    // The size of a TIFF that AppKit published beside no PNG. A socket pair
    // holds a few kilobytes, so sleeping between reads took over 15 seconds.
    const MIB: usize = 1024 * 1024;
    const BLOCKS: usize = 26;
    const DEADLINE: Duration = Duration::from_secs(10);
    // Write the TIFF tag and stream large blocks so the deadline measures
    // the socket reader. Replace the shell so a timeout reaps the writer.
    let item = acquire(
        &mut shell(&format!(
            r"printf '\007' && exec /bin/dd if=/dev/zero bs={MIB} count={BLOCKS}"
        )),
        Instant::now() + DEADLINE,
        OUTPUT_LIMIT,
    )?;
    assert!(matches!(item.as_ref().map(ClipboardItem::entries),
        Some([ClipboardEntry::Image(image)])
            if image.format == ImageFormat::Tiff && image.bytes.len() == BLOCKS * MIB));
    Ok(())
}
