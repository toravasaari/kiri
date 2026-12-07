use super::*;

/// The placement of row `y` of image `image` as number `number`, the way
/// kitty's placed adapter writes it: 3 cells of 10 × 20 pixels.
fn place(image: u32, number: u32, y: u32) -> String {
    format!("\x1b_Ga=p,i={image},p={number},x=0,y={y},w=30,h=20,c=3,r=1,C=1,z=-2,q=2\x1b\\")
}

fn delete(image: u32, number: u32) -> String {
    format!("\x1b_Ga=d,d=i,i={image},p={number},q=2\x1b\\")
}

fn fed(bytes: &str) -> Screen {
    let mut screen = Screen::new();
    screen.feed(bytes);
    screen
}

/// Each placement's image, number, row and column.
fn cells(screen: &Screen) -> Vec<(u32, u32, usize, usize)> {
    (screen.placements().iter())
        .map(|p| (p.image, p.number, p.row, p.column))
        .collect()
}

#[test]
fn a_row_is_what_was_written_to_it_since_its_erase_without_the_moves() {
    let screen = fed("\x1b[2;1Hab\x1b[1;1Hx\x1b[2;5H\x1b[31mc\x1b[1;1H\x1b[2Ky");
    assert_eq!(screen.rows(), ["y", "ab\x1b[31mc"]);
    let screen = fed("\x1b[1;1Ha\x1b[2;1Hb\x1b[H\x1b[2J");
    assert_eq!(screen.rows(), ["", ""]);
}

#[test]
fn nothing_is_kept_before_the_first_move() {
    let screen = fed("lost\x1b[1;1Hkept");
    assert_eq!(screen.rows(), ["kept"]);
}

#[test]
fn a_scroll_moves_the_rows_seen_so_far_and_blanks_those_that_come_in() {
    let screen = fed("\x1b[1;1Ha\x1b[2;1Hb\x1b[3;1Hc\x1b[1S");
    assert_eq!(screen.rows(), ["b", "c", ""]);
    let screen = fed("\x1b[1;1Ha\x1b[2;1Hb\x1b[3;1Hc\x1b[2T");
    assert_eq!(screen.rows(), ["", "", "a"]);
}

#[test]
fn the_end_of_an_update_is_no_part_of_a_row_and_its_start_is() {
    let screen = fed("\x1b[1;1H\x1b[?2026ha\x1b[?2026l");
    assert_eq!(screen.rows(), ["\x1b[?2026ha"]);
}

#[test]
fn an_image_is_placed_at_the_cursor_s_cell() {
    // Characters and moves right count, wide ones twice; a link, a saved
    // and restored cursor and the placement itself move nothing.
    let bytes = format!(
        "\x1b[3;4Hab\x1b]8;;u\x1b\\界\x1b]8;;\x1b\\\x1b[2C\x1b7  \x1b8{}",
        place(7, 21, 40)
    );
    let screen = fed(&bytes);
    assert_eq!(cells(&screen), [(7, 21, 3, 10)]);
    let placed = &screen.placements()[0];
    assert_eq!(
        (placed.x, placed.y, placed.width, placed.height),
        (0, 40, 30, 20)
    );
    assert_eq!((placed.columns, placed.rows, placed.z), (3, 1, -2));
    // The row keeps what was written, the placement too.
    assert!(screen.rows()[2].ends_with(&place(7, 21, 40)));
}

#[test]
fn a_move_to_a_column_and_back_lands_where_it_says() {
    let bytes = format!(
        "\x1b[1;1Habcdef\x1b[3D{}\x1b[9G{}",
        place(1, 1, 0),
        place(1, 2, 0)
    );
    assert_eq!(cells(&fed(&bytes)), [(1, 1, 1, 4), (1, 2, 1, 9)]);
}

#[test]
fn text_and_erases_over_a_placement_leave_it() {
    let bytes = format!("\x1b[1;1H{}bar\x1b[1;1H\x1b[2K\x1b[5X", place(7, 1, 0));
    assert_eq!(cells(&fed(&bytes)), [(7, 1, 1, 1)]);
}

#[test]
fn a_clear_takes_every_placement_away() {
    let bytes = format!(
        "\x1b[1;1H{}\x1b[2;1H{}\x1b[H\x1b[2J",
        place(7, 1, 0),
        place(8, 2, 0)
    );
    assert!(fed(&bytes).placements().is_empty());
}

#[test]
fn a_delete_by_number_takes_that_placement_alone() {
    let bytes = format!(
        "\x1b[1;1H{}\x1b[2;1H{}\x1b[3;1H{}{}",
        place(7, 1, 0),
        place(7, 2, 20),
        place(8, 1, 0),
        delete(7, 1)
    );
    assert_eq!(cells(&fed(&bytes)), [(7, 2, 2, 1), (8, 1, 3, 1)]);
}

#[test]
fn a_delete_of_an_image_takes_all_its_placements() {
    let bytes = format!(
        "\x1b[1;1H{}\x1b[2;1H{}\x1b[3;1H{}\x1b_Ga=d,d=I,i=7,q=2\x1b\\",
        place(7, 1, 0),
        place(7, 2, 20),
        place(8, 1, 0),
    );
    assert_eq!(cells(&fed(&bytes)), [(8, 1, 3, 1)]);
    let all = format!("\x1b[1;1H{}\x1b_Ga=d,d=a,q=2\x1b\\", place(7, 1, 0));
    assert!(fed(&all).placements().is_empty());
}

#[test]
fn the_same_placement_again_is_one() {
    let bytes = format!("\x1b[1;1H{}{}", place(7, 1, 0), place(7, 1, 0));
    let screen = fed(&bytes);
    assert_eq!(cells(&screen), [(7, 1, 1, 1)]);
    assert!(screen.stuck().is_empty());
}

#[test]
fn a_number_placed_again_with_another_crop_or_cell_leaves_the_old_one_stuck() {
    // Another crop: the old stays stuck, and the delete takes the new one.
    let bytes = format!(
        "\x1b[1;1H{}{}{}\x1b[H\x1b[2J",
        place(7, 1, 0),
        place(7, 1, 20),
        delete(7, 1)
    );
    let screen = fed(&bytes);
    assert!(screen.placements().is_empty());
    assert_eq!(screen.stuck().len(), 1);
    assert_eq!(screen.stuck()[0].y, 0);
    // Another cell.
    let bytes = format!("\x1b[1;1H{}\x1b[2;1H{}", place(7, 1, 0), place(7, 1, 0));
    let screen = fed(&bytes);
    assert_eq!(cells(&screen), [(7, 1, 2, 1)]);
    assert_eq!(screen.stuck().len(), 1);
}

#[test]
fn a_placement_without_a_number_is_one_more_each_time() {
    let band = "\x1b_Ga=p,i=9,C=1,Y=1,z=1\x1b\\";
    let screen = fed(&format!("\x1b[1;1H{band}{band}"));
    assert_eq!(cells(&screen), [(9, 0, 1, 1), (9, 0, 1, 1)]);
    assert!(screen.stuck().is_empty());
}

#[test]
fn a_virtual_placement_and_a_send_place_nothing() {
    let bytes = "\x1b[1;1H\x1b_Ga=T,U=1,i=7,f=24,s=1,v=1;AAAA\x1b\\\x1b_Ga=t,i=8;AAAA\x1b\\\
                 \x1b_Ga=q,i=32;AAAA\x1b\\";
    assert!(fed(bytes).placements().is_empty());
    let shown = "\x1b[1;1H\x1b_Ga=T,i=7,f=24,s=1,v=1;AAAA\x1b\\";
    assert_eq!(cells(&fed(shown)), [(7, 0, 1, 1)]);
}

#[test]
fn a_scroll_moves_the_placements_with_the_text() {
    let bytes = format!(
        "\x1b[1;1H{}\x1b[2;1H{}\x1b[3;1Hc\x1b[1S",
        place(7, 1, 0),
        place(7, 2, 20)
    );
    assert_eq!(cells(&fed(&bytes)), [(7, 2, 1, 1)]);
    let bytes = format!("\x1b[1;1H{}\x1b[2;1H\x1b[3;1Hc\x1b[2T", place(7, 1, 0));
    assert_eq!(cells(&fed(&bytes)), [(7, 1, 3, 1)]);
}

#[test]
fn replay_gives_the_rows_after_each_frame() {
    let frames = ["\x1b[1;1Ha".to_owned(), "b\x1b[2;1Hc".to_owned()];
    // The second frame starts with no row under the cursor.
    assert_eq!(replay(&frames), [vec!["a"], vec!["a", "c"]]);
}
