// Asks macOS for the microphone and camera once you're signed in, rather
// than in the middle of your first call. macOS only asks the first time;
// after that these return at once, without turning anything on.

use block2::RcBlock;
use objc2::runtime::Bool;
use objc2::{class, msg_send};
use objc2_foundation::{NSBundle, NSString};

#[link(name = "AVFoundation", kind = "framework")]
extern "C" {
    static AVMediaTypeAudio: &'static NSString;
    static AVMediaTypeVideo: &'static NSString;
}

fn request(media_type: &'static NSString, then: impl Fn() + 'static) {
    let done = RcBlock::new(move |_granted: Bool| then());
    // SAFETY: +[AVCaptureDevice requestAccessForMediaType:completionHandler:]
    // copies the block, and may be called from any thread.
    unsafe {
        let _: () = msg_send![
            class!(AVCaptureDevice),
            requestAccessForMediaType: media_type,
            completionHandler: &*done
        ];
    }
}

/// The microphone, then the camera. Only in a bundled app: without its
/// Info.plist saying what they're for, macOS kills a process that asks.
pub fn ask() {
    if NSBundle::mainBundle().bundleIdentifier().is_none() {
        return;
    }
    // SAFETY: AVFoundation's constants, there for the life of the process.
    unsafe { request(AVMediaTypeAudio, || request(AVMediaTypeVideo, || {})) };
}
