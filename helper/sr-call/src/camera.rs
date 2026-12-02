//! The camera, through AVFoundation: 640×480 frames (as Signal Desktop asks of its camera), NV12
//! with full-range luma, packed (no row padding) and handed to a callback on the capture queue.
//! WebRTC's own capturers aren't in RingRTC's build, so the frames go to RingRTC from here.

use std::sync::Arc;

use objc2::{AllocAnyThread, DefinedClass, define_class, msg_send, rc::Retained, runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject}};
use objc2_av_foundation::{
    AVAuthorizationStatus, AVCaptureConnection, AVCaptureDevice, AVCaptureDeviceInput, AVCaptureOutput, AVCaptureSession, AVCaptureSessionPreset640x480, AVCaptureVideoDataOutput,
    AVCaptureVideoDataOutputSampleBufferDelegate, AVMediaTypeVideo,
};
use objc2_core_media::CMSampleBuffer;
use objc2_core_video::{
    CVPixelBuffer, CVPixelBufferGetBaseAddressOfPlane, CVPixelBufferGetBytesPerRowOfPlane, CVPixelBufferGetHeight, CVPixelBufferGetHeightOfPlane, CVPixelBufferGetPixelFormatType, CVPixelBufferGetWidth,
    CVPixelBufferLockBaseAddress, CVPixelBufferLockFlags, CVPixelBufferUnlockBaseAddress, kCVPixelBufferPixelFormatTypeKey, kCVPixelFormatType_420YpCbCr8BiPlanarFullRange,
};
use objc2_foundation::{NSDictionary, NSNumber, NSString};

/// Called with each frame: width, height, NV12 planes back to back (Y, then CbCr).
pub type OnFrame = Arc<dyn Fn(u32, u32, &[u8]) + Send + Sync>;

pub struct Ivars {
    on_frame: OnFrame,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements, and `Delegate` doesn't implement Drop.
    #[unsafe(super(NSObject))]
    #[name = "SRCallCameraDelegate"]
    #[ivars = Ivars]
    struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}

    unsafe impl AVCaptureVideoDataOutputSampleBufferDelegate for Delegate {
        #[unsafe(method(captureOutput:didOutputSampleBuffer:fromConnection:))]
        fn did_output(&self, _output: &AVCaptureOutput, sample: &CMSampleBuffer, _connection: &AVCaptureConnection) {
            // SAFETY: AVFoundation hands a live sample buffer for the length of this call.
            let Some(image) = (unsafe { sample.image_buffer() }) else { return };
            if let Some((w, h, nv12)) = packed_nv12(&image) {
                (self.ivars().on_frame)(w, h, &nv12);
            }
        }
    }
);

impl Delegate {
    fn new(on_frame: OnFrame) -> Retained<Self> {
        let this = Self::alloc().set_ivars(Ivars { on_frame });
        // SAFETY: NSObject's init on a freshly allocated object.
        unsafe { msg_send![super(this), init] }
    }
}

/// The frame's two planes without their row padding.
fn packed_nv12(buffer: &CVPixelBuffer) -> Option<(u32, u32, Vec<u8>)> {
    if CVPixelBufferGetPixelFormatType(buffer) != kCVPixelFormatType_420YpCbCr8BiPlanarFullRange {
        return None;
    }
    let (w, h) = (CVPixelBufferGetWidth(buffer), CVPixelBufferGetHeight(buffer));
    if w == 0 || h == 0 || w % 2 == 1 || h % 2 == 1 {
        return None;
    }
    // SAFETY: a read-only lock, released below; the planes' addresses are valid while locked.
    if unsafe { CVPixelBufferLockBaseAddress(buffer, CVPixelBufferLockFlags::ReadOnly) } != 0 {
        return None;
    }
    let mut out = Vec::with_capacity(w * h * 3 / 2);
    for plane in 0..2 {
        let base = CVPixelBufferGetBaseAddressOfPlane(buffer, plane) as *const u8;
        let stride = CVPixelBufferGetBytesPerRowOfPlane(buffer, plane);
        let rows = CVPixelBufferGetHeightOfPlane(buffer, plane).min(if plane == 0 { h } else { h / 2 });
        if base.is_null() || stride < w {
            break;
        }
        for row in 0..rows {
            // SAFETY: `row < rows` and `w <= stride`, inside the locked plane.
            out.extend_from_slice(unsafe { std::slice::from_raw_parts(base.add(row * stride), w) });
        }
    }
    // SAFETY: the lock taken above.
    unsafe { CVPixelBufferUnlockBaseAddress(buffer, CVPixelBufferLockFlags::ReadOnly) };
    (out.len() == w * h * 3 / 2).then_some((w as u32, h as u32, out))
}

/// The camera running; it stops when dropped.
pub struct Camera {
    session: Retained<AVCaptureSession>,
    _output: Retained<AVCaptureVideoDataOutput>,
    _delegate: Retained<Delegate>,
    _queue: dispatch2::DispatchRetained<dispatch2::DispatchQueue>,
}

impl Camera {
    /// Start the camera `id` (AVFoundation's unique id), or the system's when it isn't there.
    pub fn start(id: Option<&str>, on_frame: OnFrame) -> Result<Camera, String> {
        // SAFETY: AVFoundation's capture setup, on objects made and kept here.
        unsafe {
            let media = AVMediaTypeVideo.ok_or("no video media type")?;
            let chosen = id.and_then(|id| AVCaptureDevice::deviceWithUniqueID(&NSString::from_str(id)));
            let device = chosen.or_else(|| AVCaptureDevice::defaultDeviceWithMediaType(media)).ok_or("no camera")?;
            let input = AVCaptureDeviceInput::deviceInputWithDevice_error(&device).map_err(|e| e.localizedDescription().to_string())?;
            let session = AVCaptureSession::new();
            session.beginConfiguration();
            let preset = AVCaptureSessionPreset640x480;
            if session.canSetSessionPreset(preset) {
                session.setSessionPreset(preset);
            }
            if !session.canAddInput(&input) {
                session.commitConfiguration();
                return Err("the camera can't be used".into());
            }
            session.addInput(&input);
            let output = AVCaptureVideoDataOutput::new();
            let key: &NSString = &*(kCVPixelBufferPixelFormatTypeKey as *const _ as *const NSString);
            let format = NSNumber::new_u32(kCVPixelFormatType_420YpCbCr8BiPlanarFullRange);
            let settings: Retained<NSDictionary<NSString, AnyObject>> = NSDictionary::from_slices(&[key], &[&*format as &AnyObject]);
            output.setVideoSettings(Some(&settings));
            output.setAlwaysDiscardsLateVideoFrames(true);
            let delegate = Delegate::new(on_frame);
            let queue = dispatch2::DispatchQueue::new("dev.signal-rune.sr.call.camera", None);
            output.setSampleBufferDelegate_queue(Some(ProtocolObject::from_ref(&*delegate)), Some(&queue));
            if !session.canAddOutput(&output) {
                session.commitConfiguration();
                return Err("the camera's frames can't be read".into());
            }
            session.addOutput(&output);
            session.commitConfiguration();
            session.startRunning();
            Ok(Camera { session, _output: output, _delegate: delegate, _queue: queue })
        }
    }
}

impl Drop for Camera {
    fn drop(&mut self) {
        // SAFETY: the session made in `start`.
        unsafe { self.session.stopRunning() };
    }
}

/// Whether this program may use the camera: "granted", "denied", "restricted" or "undetermined".
pub fn access() -> &'static str {
    // SAFETY: a class method with a constant media type.
    let status = unsafe { AVMediaTypeVideo.map(|m| AVCaptureDevice::authorizationStatusForMediaType(m)) };
    match status {
        Some(AVAuthorizationStatus::Authorized) => "granted",
        Some(AVAuthorizationStatus::Denied) => "denied",
        Some(AVAuthorizationStatus::Restricted) => "restricted",
        _ => "undetermined",
    }
}

/// Ask macOS for the camera (it asks the person the first time) and wait for the answer.
pub fn request() -> bool {
    let (tx, rx) = std::sync::mpsc::channel();
    let block = block2::RcBlock::new(move |granted: objc2::runtime::Bool| {
        let _ = tx.send(granted.as_bool());
    });
    // SAFETY: a class method with a constant media type and a block it may call on any queue.
    let Some(media) = (unsafe { AVMediaTypeVideo }) else { return false };
    unsafe { AVCaptureDevice::requestAccessForMediaType_completionHandler(media, &block) };
    rx.recv().unwrap_or(false)
}

/// The system's camera (its unique id).
pub fn default_id() -> Option<String> {
    // SAFETY: a class method with a constant media type.
    unsafe { AVMediaTypeVideo.and_then(|m| AVCaptureDevice::defaultDeviceWithMediaType(m)).map(|d| d.uniqueID().to_string()) }
}

/// The cameras there are: (unique id, name).
pub fn list() -> Vec<(String, String)> {
    // SAFETY: a class method listing devices.
    #[allow(deprecated)]
    let devices = unsafe { AVMediaTypeVideo.map(|m| AVCaptureDevice::devicesWithMediaType(m)) };
    devices.map(|list| list.iter().map(|d| unsafe { (d.uniqueID().to_string(), d.localizedName().to_string()) }).collect()).unwrap_or_default()
}
