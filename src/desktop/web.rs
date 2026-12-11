use super::{key_action, wide, Action, Event, Events};
use crate::{
    adblock,
    browser::{allowed, BLANK},
};
use std::{cell::Cell, os::windows::ffi::OsStrExt, path::Path, rc::Rc};
use url::Url;
use webview2_com::{Microsoft::Web::WebView2::Win32::*, *};
use windows::{
    core::{w, Interface, Result, PCWSTR, PWSTR},
    Win32::{
        Foundation::{E_POINTER, HWND, RECT},
        System::Com::IStream,
        UI::Input::KeyboardAndMouse::{GetKeyState, VK_CONTROL, VK_MENU, VK_SHIFT},
    },
};

pub fn start_environment(events: Events, data_dir: &Path) -> Result<()> {
    let path: Vec<u16> = data_dir.as_os_str().encode_wide().chain([0]).collect();
    let handler =
        CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(move |code, env| {
            events.post(Event::Environment(
                code.and_then(|_| env.ok_or_else(|| E_POINTER.into())),
            ));
            Ok(())
        }));
    unsafe {
        CreateCoreWebView2EnvironmentWithOptions(
            PCWSTR::null(),
            PCWSTR(path.as_ptr()),
            None::<&ICoreWebView2EnvironmentOptions>,
            &handler,
        )
    }
}

pub fn start_view(
    env: &ICoreWebView2Environment,
    events: Events,
    parent: HWND,
    id: i32,
    generation: u64,
) -> Result<()> {
    let handler =
        CreateCoreWebView2ControllerCompletedHandler::create(Box::new(move |code, controller| {
            events.post(Event::Controller(
                id,
                generation,
                code.and_then(|_| controller.ok_or_else(|| E_POINTER.into())),
            ));
            Ok(())
        }));
    unsafe { env.CreateCoreWebView2Controller(parent, &handler) }
}

fn read_wide(read: impl FnOnce(*mut PWSTR) -> Result<()>) -> Result<String> {
    let mut value = PWSTR::null();
    let result = read(&mut value);
    let value = take_pwstr(value);
    result.map(|_| value)
}

#[derive(Clone)]
struct SiteTheme {
    enabled: Rc<Cell<bool>>,
    events: Events,
    id: i32,
    generation: u64,
}

impl SiteTheme {
    fn apply(&self, web: &ICoreWebView2) -> Result<()> {
        let enabled = self.enabled.get();
        let parameters = if enabled {
            w!(r#"{"enabled":true}"#)
        } else {
            w!(r#"{"enabled":false}"#)
        };
        let theme = self.clone();
        let callback =
            CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |result, _| {
                if let Err(error) = result {
                    theme.events.post(Event::ThemeFailed(
                        theme.id,
                        theme.generation,
                        enabled,
                        error.to_string(),
                    ));
                }
                Ok(())
            }));
        unsafe {
            web.CallDevToolsProtocolMethod(
                w!("Emulation.setAutoDarkModeOverride"),
                parameters,
                &callback,
            )
        }
    }
}

// A WebView2 new-window request blocks the opener until the deferral is completed.
pub struct Popup {
    args: ICoreWebView2NewWindowRequestedEventArgs,
    deferral: ICoreWebView2Deferral,
}

impl Popup {
    fn requested(args: &ICoreWebView2NewWindowRequestedEventArgs, url: &str) -> Result<bool> {
        if url == BLANK {
            return Ok(true);
        }
        let name = args
            .cast::<ICoreWebView2NewWindowRequestedEventArgs2>()
            .and_then(|args| read_wide(|out| unsafe { args.Name(out) }))
            .unwrap_or_default();
        let features = unsafe { args.WindowFeatures()? };
        let mut size = Default::default();
        let mut position = Default::default();
        unsafe {
            features.HasSize(&mut size)?;
            features.HasPosition(&mut position)?;
        }
        Ok(size.as_bool()
            || position.as_bool()
            || (!name.is_empty() && !name.eq_ignore_ascii_case("_blank")))
    }

    pub fn attach(self, web: &ICoreWebView2) -> Result<()> {
        unsafe { self.args.SetNewWindow(web) }
    }
}

impl Drop for Popup {
    fn drop(&mut self) {
        let _ = unsafe { self.deferral.Complete() };
    }
}

pub struct View {
    controller: ICoreWebView2Controller,
    pub web: ICoreWebView2,
    pub generation: u64,
    pub used: u64,
    pub return_to_express: bool,
    pub loading: bool,
    filtering: bool,
    theme: SiteTheme,
}

impl View {
    pub fn attach(
        controller: ICoreWebView2Controller,
        env: &ICoreWebView2Environment,
        events: &Events,
        id: i32,
        generation: u64,
    ) -> Result<Self> {
        let configured = unsafe {
            controller
                .SetIsVisible(false)
                .and_then(|_| controller.CoreWebView2())
        };
        let web = match configured {
            Ok(web) => web,
            Err(err) => {
                let _ = unsafe { controller.Close() };
                return Err(err);
            }
        };
        let view = Self {
            controller,
            web,
            generation,
            used: 0,
            return_to_express: false,
            loading: false,
            filtering: false,
            theme: SiteTheme {
                enabled: Rc::new(Cell::new(false)),
                events: events.clone(),
                id,
                generation,
            },
        };
        view.bind(env, events, id)?;
        Ok(view)
    }

    fn bind(&self, env: &ICoreWebView2Environment, events: &Events, id: i32) -> Result<()> {
        let generation = self.generation;
        let mut token = 0;
        unsafe {
            let settings = self.web.Settings()?;
            settings.SetAreHostObjectsAllowed(false)?;
            settings.SetIsWebMessageEnabled(false)?;
            if let Ok(controller) = self.controller.cast::<ICoreWebView2Controller4>() {
                controller.SetAllowExternalDrop(false)?;
            }

            let theme = self.theme.clone();
            self.web.add_ContentLoading(
                &ContentLoadingEventHandler::create(Box::new(move |web, _| {
                    if let Some(web) = web.filter(|_| theme.enabled.get()) {
                        theme.apply(&web)?;
                    }
                    Ok(())
                })),
                &mut token,
            )?;

            let queue = events.clone();
            self.web.add_NavigationStarting(
                &NavigationStartingEventHandler::create(Box::new(move |_, args| {
                    let Some(args) = args else { return Ok(()) };
                    let url = read_wide(|out| args.Uri(out))?;
                    if url != BLANK && !allowed(&url) {
                        return args.SetCancel(true);
                    }
                    queue.post(Event::Started(id, generation));
                    Ok(())
                })),
                &mut token,
            )?;

            let queue = events.clone();
            self.web.add_NavigationCompleted(
                &NavigationCompletedEventHandler::create(Box::new(move |_, args| {
                    let Some(args) = args else { return Ok(()) };
                    let mut success = Default::default();
                    let mut error = Default::default();
                    args.IsSuccess(&mut success)?;
                    args.WebErrorStatus(&mut error)?;
                    queue.post(Event::Finished(id, generation, success.as_bool(), error));
                    Ok(())
                })),
                &mut token,
            )?;

            let queue = events.clone();
            self.web.add_SourceChanged(
                &SourceChangedEventHandler::create(Box::new(move |_, _| {
                    queue.post(Event::Metadata(id, generation));
                    Ok(())
                })),
                &mut token,
            )?;

            let queue = events.clone();
            self.web.add_DocumentTitleChanged(
                &DocumentTitleChangedEventHandler::create(Box::new(move |_, _| {
                    queue.post(Event::Metadata(id, generation));
                    Ok(())
                })),
                &mut token,
            )?;

            let queue = events.clone();
            self.web.add_HistoryChanged(
                &HistoryChangedEventHandler::create(Box::new(move |_, _| {
                    queue.post(Event::Metadata(id, generation));
                    Ok(())
                })),
                &mut token,
            )?;

            let queue = events.clone();
            self.web.add_NewWindowRequested(
                &NewWindowRequestedEventHandler::create(Box::new(move |_, args| {
                    let Some(args) = args else { return Ok(()) };
                    args.SetHandled(true)?;
                    let mut initiated = Default::default();
                    args.IsUserInitiated(&mut initiated)?;
                    if initiated.as_bool() {
                        let url = read_wide(|out| args.Uri(out))?;
                        if (url == BLANK || allowed(&url)) && Popup::requested(&args, &url)? {
                            let deferral = args.GetDeferral()?;
                            queue.post(Event::Popup(id, generation, url, Popup { args, deferral }));
                        } else if allowed(&url) {
                            queue.post(Event::NewTab(id, generation, url));
                        }
                    }
                    Ok(())
                })),
                &mut token,
            )?;

            let queue = events.clone();
            self.web.add_WindowCloseRequested(
                &WindowCloseRequestedEventHandler::create(Box::new(move |_, _| {
                    queue.post(Event::ClosePopup(id, generation));
                    Ok(())
                })),
                &mut token,
            )?;

            if let Ok(web) = self.web.cast::<ICoreWebView2_18>() {
                web.add_LaunchingExternalUriScheme(
                    &LaunchingExternalUriSchemeEventHandler::create(Box::new(|_, args| {
                        if let Some(args) = args {
                            args.SetCancel(true)?;
                        }
                        Ok(())
                    })),
                    &mut token,
                )?;
            }

            let queue = events.clone();
            self.web.add_ProcessFailed(
                &ProcessFailedEventHandler::create(Box::new(move |_, args| {
                    let Some(args) = args else { return Ok(()) };
                    let mut kind = Default::default();
                    args.ProcessFailedKind(&mut kind)?;
                    if kind == COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED
                        || kind == COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED
                    {
                        queue.post(Event::ProcessFailed(
                            id,
                            generation,
                            kind == COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED,
                        ));
                    }
                    Ok(())
                })),
                &mut token,
            )?;

            let filter_env = env.clone();
            self.web.add_WebResourceRequested(
                &WebResourceRequestedEventHandler::create(Box::new(move |_, args| {
                    let Some(args) = args else { return Ok(()) };
                    let mut context = Default::default();
                    args.ResourceContext(&mut context)?;
                    if context == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT {
                        return Ok(());
                    }
                    let request = args.Request()?;
                    let text = read_wide(|out| request.Uri(out))?;
                    if let Ok(url) = Url::parse(&text) {
                        if matches!(url.scheme(), "https" | "http")
                            && url.host_str().is_some_and(adblock::blocks)
                        {
                            let response = filter_env.CreateWebResourceResponse(
                                None::<&IStream>,
                                403,
                                w!("Blocked"),
                                w!("Cache-Control: no-store"),
                            )?;
                            args.SetResponse(&response)?;
                        }
                    }
                    Ok(())
                })),
                &mut token,
            )?;

            let queue = events.clone();
            let fullscreen = Rc::new(Cell::new(false));
            let element = fullscreen.clone();
            self.web.add_ContainsFullScreenElementChanged(
                &ContainsFullScreenElementChangedEventHandler::create(Box::new(move |web, _| {
                    let Some(web) = web else { return Ok(()) };
                    let mut value = Default::default();
                    web.ContainsFullScreenElement(&mut value)?;
                    element.set(value.as_bool());
                    queue.post(Event::FullscreenChanged(id, generation));
                    Ok(())
                })),
                &mut token,
            )?;

            let queue = events.clone();
            self.controller.add_AcceleratorKeyPressed(
                &AcceleratorKeyPressedEventHandler::create(Box::new(move |_, args| {
                    let Some(args) = args else { return Ok(()) };
                    let mut kind = Default::default();
                    let mut key = 0;
                    args.KeyEventKind(&mut kind)?;
                    if kind != COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN
                        && kind != COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN
                    {
                        return Ok(());
                    }
                    args.VirtualKey(&mut key)?;
                    let action = if key == 0x1b && fullscreen.get() {
                        Some(Action::ExitFullscreen)
                    } else {
                        key_action(
                            key,
                            pressed(VK_CONTROL.0),
                            pressed(VK_SHIFT.0),
                            pressed(VK_MENU.0),
                        )
                    };
                    if let Some(action) = action {
                        args.SetHandled(true)?;
                        let mut status = Default::default();
                        args.PhysicalKeyStatus(&mut status)?;
                        if !status.WasKeyDown.as_bool() {
                            queue.post(Event::Action(action));
                        }
                    }
                    Ok(())
                })),
                &mut token,
            )?;
        }
        Ok(())
    }

    pub fn set_filtering(&mut self, enabled: bool) -> Result<()> {
        if self.filtering == enabled {
            return Ok(());
        }
        let context = COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL;
        let web22 = self.web.cast::<ICoreWebView2_22>().ok();
        let change = |pattern: &[u16], add: bool| unsafe {
            let uri = PCWSTR(pattern.as_ptr());
            if let Some(web) = &web22 {
                let sources = COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL;
                if add {
                    web.AddWebResourceRequestedFilterWithRequestSourceKinds(uri, context, sources)
                } else {
                    web.RemoveWebResourceRequestedFilterWithRequestSourceKinds(
                        uri, context, sources,
                    )
                }
            } else if add {
                self.web.AddWebResourceRequestedFilter(uri, context)
            } else {
                self.web.RemoveWebResourceRequestedFilter(uri, context)
            }
        };
        let patterns: Vec<_> = adblock::resource_filters().map(|uri| wide(&uri)).collect();
        for (index, pattern) in patterns.iter().enumerate() {
            if let Err(error) = change(pattern, enabled) {
                for applied in &patterns[..index] {
                    let _ = change(applied, !enabled);
                }
                return Err(error);
            }
        }
        self.filtering = enabled;
        Ok(())
    }

    pub fn set_dark(&self, enabled: bool) -> Result<()> {
        let previous = self.theme.enabled.replace(enabled);
        if let Ok(web) = self.web.cast::<ICoreWebView2_13>() {
            let scheme = if enabled {
                COREWEBVIEW2_PREFERRED_COLOR_SCHEME_DARK
            } else {
                COREWEBVIEW2_PREFERRED_COLOR_SCHEME_AUTO
            };
            unsafe {
                web.Profile()?.SetPreferredColorScheme(scheme)?;
            }
        }
        if let Ok(controller) = self.controller.cast::<ICoreWebView2Controller2>() {
            let [r, g, b] = if enabled {
                [25, 31, 40]
            } else {
                [255, 255, 255]
            };
            unsafe {
                controller.SetDefaultBackgroundColor(COREWEBVIEW2_COLOR {
                    A: 255,
                    R: r,
                    G: g,
                    B: b,
                })?;
            }
        }
        if enabled || previous {
            self.theme.apply(&self.web)?;
        }
        Ok(())
    }

    pub fn navigate(&self, url: &str) -> Result<()> {
        unsafe { self.web.Navigate(PCWSTR(wide(url).as_ptr())) }
    }

    pub fn url(&self) -> Result<String> {
        read_wide(|out| unsafe { self.web.Source(out) })
    }

    pub fn title(&self) -> Result<String> {
        read_wide(|out| unsafe { self.web.DocumentTitle(out) })
    }

    pub fn can_go(&self, forward: bool) -> bool {
        let mut result = Default::default();
        let status = unsafe {
            if forward {
                self.web.CanGoForward(&mut result)
            } else {
                self.web.CanGoBack(&mut result)
            }
        };
        status.is_ok() && result.as_bool()
    }

    pub fn set_bounds(&self, rect: RECT) {
        let _ = unsafe { self.controller.SetBounds(rect) };
    }

    pub fn show(&self, visible: bool) {
        unsafe {
            if let Ok(web) = self.web.cast::<ICoreWebView2_19>() {
                let level = if visible {
                    COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL
                } else {
                    COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
                };
                let _ = web.SetMemoryUsageTargetLevel(level);
            }
            let _ = self.controller.SetIsVisible(visible);
        }
    }

    pub fn playing_audio(&self) -> bool {
        let mut playing = Default::default();
        self.web.cast::<ICoreWebView2_8>().is_ok_and(|web| unsafe {
            web.IsDocumentPlayingAudio(&mut playing).is_ok() && playing.as_bool()
        })
    }

    pub fn contains_fullscreen(&self) -> bool {
        let mut value = Default::default();
        unsafe { self.web.ContainsFullScreenElement(&mut value).is_ok() && value.as_bool() }
    }

    pub fn exit_fullscreen(&self) {
        unsafe {
            let _ = self.web.ExecuteScript(
                w!("if (document.fullscreenElement) document.exitFullscreen()"),
                None::<&ICoreWebView2ExecuteScriptCompletedHandler>,
            );
        }
    }

    pub fn parent_moved(&self) {
        let _ = unsafe { self.controller.NotifyParentWindowPositionChanged() };
    }

    pub fn focus(&self) -> Result<()> {
        unsafe {
            self.controller
                .MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC)
        }
    }

    pub fn downloads(&self) -> Result<()> {
        let web = self.web.cast::<ICoreWebView2_9>()?;
        unsafe { web.OpenDefaultDownloadDialog() }
    }
}

impl Drop for View {
    fn drop(&mut self) {
        let _ = unsafe { self.controller.Close() };
    }
}

pub fn pressed(key: u16) -> bool {
    unsafe { GetKeyState(i32::from(key)) < 0 }
}
