#![allow(unsafe_code)]

use std::ffi::{CStr, c_void};

use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Bool};
use objc2::{Encode, Encoding, msg_send};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::{NSArray, NSNumber, NSString};
use rune_motion::CycleDot;

use super::{Placement, SpinnerLayers, Spinners, begin_time, keyframes, still};
use crate::Color;

#[repr(transparent)]
#[derive(Clone, Copy)]
struct CgColor(*const c_void);

// SAFETY: a CGColorRef, which the Objective-C runtime encodes as a pointer to an opaque struct.
unsafe impl Encode for CgColor {
    const ENCODING: Encoding = Encoding::Pointer(&Encoding::Struct("CGColor", &[]));
}

#[repr(C)]
#[derive(Clone, Copy)]
struct FrameRateRange {
    minimum: f32,
    maximum: f32,
    preferred: f32,
}

// SAFETY: laid out as CAFrameRateRange: three floats.
unsafe impl Encode for FrameRateRange {
    const ENCODING: Encoding = Encoding::Struct("CAFrameRateRange", &[Encoding::Float, Encoding::Float, Encoding::Float]);
}

#[link(name = "QuartzCore", kind = "framework")]
unsafe extern "C" {
    fn CACurrentMediaTime() -> f64;
}

fn rect(r: [f64; 4]) -> CGRect {
    CGRect { origin: CGPoint { x: r[0], y: r[1] }, size: CGSize { width: r[2], height: r[3] } }
}

fn class(name: &CStr) -> Option<&'static AnyClass> { AnyClass::get(name) }

fn layer() -> Option<Retained<AnyObject>> {
    // SAFETY: +[CALayer layer] on the main thread returns an autoreleased layer, retained here.
    unsafe { msg_send![class(c"CALayer")?, layer] }
}

fn opacity_animation(dot: &CycleDot, epoch: f64, fps: f32) -> Option<Retained<AnyObject>> {
    let (times, values) = keyframes(&dot.cycle);
    let times: Vec<_> = times.into_iter().map(NSNumber::new_f64).collect();
    let values: Vec<_> = values.into_iter().map(NSNumber::new_f64).collect();
    let (times, values) = (NSArray::from_retained_slice(&times), NSArray::from_retained_slice(&values));
    let path = NSString::from_str("opacity");
    // SAFETY: CAKeyframeAnimation setters on the main thread, each with the type its property
    // declares (NSArray of NSNumber, CFTimeInterval, float, BOOL, CAFrameRateRange).
    unsafe {
        let anim: Retained<AnyObject> = msg_send![class(c"CAKeyframeAnimation")?, animationWithKeyPath: &*path];
        let _: () = msg_send![&*anim, setValues: &*values];
        let _: () = msg_send![&*anim, setKeyTimes: &*times];
        let _: () = msg_send![&*anim, setDuration: f64::from(dot.cycle.period.max(1e-3))];
        let _: () = msg_send![&*anim, setRepeatCount: f32::INFINITY];
        let _: () = msg_send![&*anim, setBeginTime: begin_time(epoch, &dot.cycle)];
        let _: () = msg_send![&*anim, setRemovedOnCompletion: Bool::NO];
        let ranged: bool = msg_send![&*anim, respondsToSelector: objc2::sel!(setPreferredFrameRateRange:)];
        if fps > 0.0 && ranged {
            let range = FrameRateRange { minimum: fps.min(30.0), maximum: fps, preferred: fps };
            let _: () = msg_send![&*anim, setPreferredFrameRateRange: range];
        }
        Some(anim)
    }
}

pub(crate) struct Layers {
    clip: Retained<AnyObject>,
    body: Retained<AnyObject>,
    dots: Vec<Retained<AnyObject>>,
}

impl SpinnerLayers for Layers {
    type Root = AnyObject;

    fn make(root: &AnyObject, dots: &'static [CycleDot], epoch: f64, fps: f32) -> Option<Self> {
        let (clip, body) = (layer()?, layer()?);
        let key = NSString::from_str("rune.dots");
        let mut made = Vec::with_capacity(dots.len());
        // SAFETY: CALayer setup on the main thread, inside the present's open transaction; each
        // layer is retained here and by its superlayer.
        unsafe {
            let _: () = msg_send![&*clip, setMasksToBounds: Bool::YES];
            let _: () = msg_send![&*clip, addSublayer: &*body];
            for dot in dots {
                let layer = layer()?;
                match still(&dot.cycle) {
                    Some(v) => { let _: () = msg_send![&*layer, setOpacity: v]; }
                    None => {
                        let _: () = msg_send![&*layer, setOpacity: dot.cycle.still];
                        let anim = opacity_animation(dot, epoch, fps)?;
                        let _: () = msg_send![&*layer, addAnimation: &*anim, forKey: &*key];
                    }
                }
                let _: () = msg_send![&*body, addSublayer: &*layer];
                made.push(layer);
            }
            let _: () = msg_send![root, addSublayer: &*clip];
        }
        Some(Layers { clip, body, dots: made })
    }

    fn place(&self, dots: &'static [CycleDot], at: &Placement) {
        // SAFETY: CALayer geometry setters on the main thread, inside the open transaction.
        unsafe {
            let _: () = msg_send![&*self.clip, setFrame: rect(at.clip)];
            let _: () = msg_send![&*self.body, setFrame: rect(at.body)];
            for (layer, dot) in self.dots.iter().zip(dots) {
                let (frame, radius) = at.dot(dot);
                let _: () = msg_send![&**layer, setFrame: rect(frame)];
                let _: () = msg_send![&**layer, setCornerRadius: radius];
            }
        }
    }

    fn paint(&self, color: Color, opacity: f32) {
        let [r, g, b] = [color.r, color.g, color.b].map(|v| f64::from(rune_motion::srgb_encode(v.clamp(0.0, 1.0))));
        let Some(ns_color) = class(c"NSColor") else { return };
        // SAFETY: NSColor and CALayer calls on the main thread; the CGColor belongs to the
        // NSColor, alive across the setters, which retain it.
        unsafe {
            let ns: *mut AnyObject = msg_send![ns_color, colorWithSRGBRed: r, green: g, blue: b, alpha: f64::from(color.a.clamp(0.0, 1.0))];
            let Some(ns) = ns.as_ref() else { return };
            let cg: CgColor = msg_send![ns, CGColor];
            let _: () = msg_send![&*self.body, setOpacity: opacity.clamp(0.0, 1.0)];
            for layer in &self.dots { let _: () = msg_send![&**layer, setBackgroundColor: cg]; }
        }
    }

    fn remove(&self) {
        // SAFETY: removes a layer this window added, on the main thread.
        unsafe { let _: () = msg_send![&*self.clip, removeFromSuperlayer]; }
    }
}

#[derive(Default)]
pub(crate) struct Host {
    root: Option<Retained<AnyObject>>,
    spinners: Spinners<Layers>,
}

impl Host {
    pub(crate) fn idle(&self) -> bool { self.spinners.idle() }

    pub(crate) fn sync(&mut self, view: &AnyObject, draws: &[super::DotsDraw], scale: f32, clock: f64, ambient: Option<f32>) {
        let Some(root) = self.root(view) else { return };
        // SAFETY: CACurrentMediaTime reads the host clock; any thread.
        let epoch = || unsafe { CACurrentMediaTime() } - clock;
        self.spinners.sync(&root, draws, scale, epoch, ambient);
    }

    fn root(&mut self, view: &AnyObject) -> Option<Retained<AnyObject>> {
        // SAFETY: NSView and CALayer calls on the main thread; the root layer is retained here and
        // by the view's layer. Its sublayers' coordinates start at the top left whichever way the
        // view's layer is flipped, and it sits under the view's hosted native views.
        unsafe {
            let host: *mut AnyObject = msg_send![view, layer];
            let host = host.as_ref()?;
            let root = match &self.root {
                Some(root) => root.clone(),
                None => {
                    let root = layer()?;
                    let _: () = msg_send![&*root, setZPosition: -1.0f64];
                    let _: () = msg_send![host, addSublayer: &*root];
                    self.root = Some(root.clone());
                    root
                }
            };
            let bounds: CGRect = msg_send![view, bounds];
            let _: () = msg_send![&*root, setFrame: bounds];
            let flipped: Bool = msg_send![host, contentsAreFlipped];
            let _: () = msg_send![&*root, setGeometryFlipped: Bool::new(!flipped.as_bool())];
            Some(root)
        }
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        self.spinners.clear();
        if let Some(root) = &self.root {
            // SAFETY: removes the layer this host added, on the main thread with its window.
            unsafe { let _: () = msg_send![&**root, removeFromSuperlayer]; }
        }
    }
}
