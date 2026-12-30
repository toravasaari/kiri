//! Printing the files after all, where the pager does not open. `print_after_all`
//! waits for the PDFs that have not opened yet, loads or decodes the images that
//! printing needs, and prints each file in turn. It is a second loop beside
//! `print_files` in `print.rs`, which prints the files as they come; the two
//! differ in a few places. The files and their messages are the ones `gather`
//! made, and the guard is the one `page_files` holds.

use crate::images::ImageKey;
use crate::present::output::Page;
use crate::typeset::diagnostic::Diagnostic;
use crate::typeset::inputs::Inputs;
use crate::typeset::model::File;

use crate::frontend::loads::{
    Guard, decode_noted, file_error, finish_loading, load_parts, waiting,
};
use crate::frontend::print::{Held, begin, print_alone, print_file, print_pdf};
use crate::frontend::route::{Show, tell_drawn, told};
use crate::frontend::{Failure, shown, tell};

use super::Unloaded;
use super::gather::{Gathered, document_parts, image_part, told_files};

/// Prints the files of `gathered` after all, when the pager did not open, as
/// `print_files` prints them: each file's warnings and error are told at its
/// place, unless `told_before` says they were told already. The PDFs that have
/// not opened yet are waited for first, and their notes are not printed. The
/// images come as `unloaded` says, and each file prints under its header,
/// after the blank line that comes between two files.
pub(super) fn print_after_all(
    show: &Show,
    gathered: &Gathered,
    unloaded: &mut Unloaded,
    told_before: bool,
    inputs: &mut Inputs,
    guard: &mut Guard,
) -> Result<(), Failure> {
    let Show {
        context,
        sending,
        settings,
        adjusted,
        failed,
        ..
    } = *show;
    let platform = context.platform;
    let one = gathered.one();
    let Gathered {
        messages,
        pictures,
        pdfs,
        alone,
        ..
    } = gathered;
    // Printed after all, so the PDFs that have not opened yet are waited for:
    // their notes are never printed.
    let mut files = gathered.files.clone();
    // Why those that came to nothing did, which is told in any case: the
    // screen may have told the errors of the other files and then not opened.
    let mut late_errors = vec![None; files.len()];
    for (number, opened) in pdfs.wait(platform, guard)? {
        match opened {
            Ok(document) => files[number].document = document.into(),
            Err(why) => late_errors[number] = Some(why),
        }
    }
    let workers = pdfs.workers();
    let images_told = images_after_all(show, gathered, &files, unloaded, inputs, guard)?;
    let mut out = begin(platform, inputs);
    let mut apart = false;
    let held = Held::new(platform, *sending);
    // The number last used for a placed piece, one for all the files.
    let mut next = sending.print_start;
    for (number, file) in files.iter().enumerate() {
        if !told_before {
            messages[number].tell_before(platform, failed);
        }
        if let Some(error) = &late_errors[number] {
            told(platform, failed, error.clone());
        }
        for warning in &images_told[number] {
            tell(platform, warning);
        }
        if messages[number].error.is_some() || late_errors[number].is_some() {
            continue;
        }
        // An image file is read as it is printed, and let go after, so that
        // no more than one is held: the pager did not open, so the files
        // were only measured.
        let key = ImageKey::from(file.name.as_str()).in_document(number);
        let image_file = pictures.image_files.iter().find(|(at, _)| *at == number);
        if let Some((_, path)) = image_file {
            let part = image_part(&files, number, path);
            let choices = (settings, adjusted, &inputs.caps);
            let read = decode_noted(context, &[part], choices, guard, &inputs.images)?;
            inputs.images.extend(read);
            if let Some(Err(error)) = inputs.images.get(&key) {
                told(
                    platform,
                    failed,
                    file_error(std::path::Path::new(&file.name), error),
                );
                inputs.images.remove(&key);
                continue;
            }
        }
        // An image alone is printed as it is without paging, not on the
        // page of the theme.
        let image = alone.as_ref().and_then(|key| inputs.images.remove(key));
        let printed = match (one, image) {
            // A PDF, its pages drawn by its worker.
            _ if workers.get(number).is_some() => {
                let pages = (&*file.document, number, file.name.as_str(), &workers);
                let counter = (&held, &mut next);
                print_pdf(show, pages, apart, inputs, counter, guard, &mut out)?
            }
            (true, Some(Ok(image))) => print_alone(image, Page::default(), inputs, &held, &mut out),
            // The file as it is: alone without a header, else under its
            // header. An image file read above is already in `inputs`, so it
            // is printed as a document is, not through `print_image`, which
            // would take it out and put it back.
            _ => print_file(
                file,
                (number, apart, one),
                inputs,
                (&held, &mut next),
                &mut out,
            ),
        };
        if image_file.is_some() {
            inputs.images.remove(&key);
        }
        shown(printed)?;
        apart = true;
        if let Some(drawn) = &messages[number].drawn {
            tell_drawn(platform, drawn, failed);
        }
    }
    Ok(())
}

/// Takes what printing needs of the images, as `unloaded` leaves them, into
/// `inputs`: the loads the reader skipped come, the images of the documents
/// load, and the pictures that were only measured are decoded. The documents
/// are those gathered, while `files` holds the PDFs that have come since; what
/// each file's images tell is returned by number, to be told at its place.
fn images_after_all(
    show: &Show,
    gathered: &Gathered,
    files: &[File],
    unloaded: &mut Unloaded,
    inputs: &mut Inputs,
    guard: &mut Guard,
) -> Result<Vec<Vec<Diagnostic>>, Failure> {
    let Show {
        context,
        settings,
        adjusted,
        ..
    } = *show;
    let platform = context.platform;
    let documents = &gathered.pictures.documents;
    // The images load first, and what they tell is told at each document's
    // place; the guard lives on to the end, as it does when they loaded before.
    let mut images_told = match std::mem::replace(unloaded, Unloaded::Nothing) {
        // The documents as gathered, a late PDF's note among them, as the
        // loads have always read them; `files` holds the PDF's document once
        // it has come.
        Unloaded::Later => {
            let parts = document_parts(documents, &gathered.files);
            let images = load_parts(context, &parts, settings, adjusted, &inputs.caps, guard)?;
            let told = told_files(&images, &parts, files, show);
            inputs.images.extend(images);
            told
        }
        // What the reader skipped comes first.
        Unloaded::Skipped(still) => {
            let came = finish_loading(&mut *waiting(platform), *still, &mut inputs.images, guard)?;
            told_files(&came, &document_parts(documents, files), files, show)
        }
        Unloaded::Nothing => vec![Vec::new(); files.len()],
    };
    // After a wait, the pictures that may be let go of came as their sizes,
    // which the pager would have decoded: printed, they are decoded now.
    if inputs.images.has_evicted() {
        let parts = document_parts(documents, files);
        let choices = (settings, adjusted, &inputs.caps);
        let noted = decode_noted(context, &parts, choices, guard, &inputs.images)?;
        let told = told_files(&noted, &parts, files, show);
        for (all, more) in images_told.iter_mut().zip(told) {
            all.extend(more);
        }
        inputs.images.extend(noted);
    }
    Ok(images_told)
}
