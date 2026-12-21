use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
use windows::Win32::Media::Audio::{
    AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK,
    AUDIOCLIENT_ACTIVATION_PARAMS, AUDIOCLIENT_ACTIVATION_PARAMS_0,
    AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK, AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS,
    ActivateAudioInterfaceAsync, IActivateAudioInterfaceAsyncOperation,
    IActivateAudioInterfaceCompletionHandler, IActivateAudioInterfaceCompletionHandler_Impl,
    IAudioCaptureClient, IAudioClient, IMMDeviceEnumerator, MMDeviceEnumerator,
    PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE,
    PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE, VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK,
    WAVEFORMATEX, eCapture, eConsole,
};
use windows::Win32::Media::MediaFoundation::{
    IMFActivate, IMFMediaBuffer, IMFMediaType, IMFSample, IMFTransform,
    MF_E_TRANSFORM_NEED_MORE_INPUT, MF_E_TRANSFORM_STREAM_CHANGE, MF_MT_AAC_PAYLOAD_TYPE,
    MF_MT_AUDIO_AVG_BYTES_PER_SECOND, MF_MT_AUDIO_BITS_PER_SAMPLE, MF_MT_AUDIO_BLOCK_ALIGNMENT,
    MF_MT_AUDIO_NUM_CHANNELS, MF_MT_AUDIO_SAMPLES_PER_SECOND, MF_MT_AVG_BITRATE, MF_MT_MAJOR_TYPE,
    MF_MT_SUBTYPE, MF_TRANSFORM_ASYNC, MFAudioFormat_AAC, MFAudioFormat_PCM, MFCreateMediaType,
    MFCreateMemoryBuffer, MFCreateSample, MFMediaType_Audio, MFT_CATEGORY_AUDIO_ENCODER,
    MFT_ENUM_FLAG_SORTANDFILTER, MFT_MESSAGE_COMMAND_DRAIN, MFT_MESSAGE_NOTIFY_END_OF_STREAM,
    MFT_OUTPUT_DATA_BUFFER, MFT_REGISTER_TYPE_INFO, MFTEnumEx,
};
use windows::Win32::System::Com::StructuredStorage::{
    PROPVARIANT, PROPVARIANT_0, PROPVARIANT_0_0, PROPVARIANT_0_0_0,
};
use windows::Win32::System::Com::{
    BLOB, CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
    CoUninitialize,
};
use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
use windows::Win32::System::Threading::{CreateEventW, SetEvent, WaitForSingleObject};
use windows::Win32::System::Variant::VT_BLOB;
use windows::core::{GUID, IUnknown, Interface, Result as WinResult, implement};

use crate::encode::mf_mft::ensure_mf_started;
use crate::replay_ring::{EncodedPacket, TrackKind};

const AUDIO_SAMPLE_RATE_HZ: u32 = 48_000;
const AAC_FRAME_BYTES: usize = 1024 * 4;
const AAC_FRAME_DURATION_100NS: i64 = (1024 * 10_000_000) / (AUDIO_SAMPLE_RATE_HZ as i64);

fn mf_set_u32(ty: &IMFMediaType, key: &GUID, value: u32) -> Result<(), String> {
    unsafe { ty.SetUINT32(key, value) }.map_err(|e| e.to_string())
}

fn mf_audio_type(subtype: &GUID) -> Result<IMFMediaType, String> {
    let ty: IMFMediaType = unsafe { MFCreateMediaType() }.map_err(|e| e.to_string())?;
    unsafe { ty.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio) }.map_err(|e| e.to_string())?;
    unsafe { ty.SetGUID(&MF_MT_SUBTYPE, subtype) }.map_err(|e| e.to_string())?;
    mf_set_u32(&ty, &MF_MT_AUDIO_NUM_CHANNELS, 2)?;
    mf_set_u32(&ty, &MF_MT_AUDIO_SAMPLES_PER_SECOND, AUDIO_SAMPLE_RATE_HZ)?;
    Ok(ty)
}

fn mf_get_u32(ty: &IMFMediaType, key: &GUID) -> Option<u32> {
    unsafe { ty.GetUINT32(key) }.ok()
}

fn starts_with_adts_syncword(data: &[u8]) -> bool {
    data.len() >= 2 && data[0] == 0xFF && (data[1] & 0xF0) == 0xF0
}

fn parse_adts_header(frame: &[u8]) -> Option<(usize, usize)> {
    if frame.len() < 7 || !starts_with_adts_syncword(frame) {
        return None;
    }
    if (frame[1] >> 1) & 0b11 != 0 {
        return None;
    }
    if (frame[2] >> 2) & 0xF == 0xF {
        return None;
    }
    let frame_len = (((frame[3] & 0x3) as usize) << 11)
        | ((frame[4] as usize) << 3)
        | ((frame[5] >> 5) as usize);
    let header_len = if frame[1] & 1 == 1 { 7 } else { 9 };
    if frame_len <= header_len || frame_len > frame.len() {
        return None;
    }
    Some((header_len, frame_len))
}

/// MP4 samples must be raw AAC access units matching the esds
/// AudioSpecificConfig. The encoder is asked for raw AAC
/// (MF_MT_AAC_PAYLOAD_TYPE == 0), but strip any valid ADTS framing an
/// encoder may still emit so the muxer invariant holds regardless.
/// Only strips when the whole sample parses as consecutive ADTS
/// frames; otherwise returns the data unchanged.
fn strip_adts_headers(data: Vec<u8>) -> Vec<u8> {
    if !starts_with_adts_syncword(&data) {
        return data;
    }
    let mut payload = Vec::with_capacity(data.len());
    let mut offset = 0;
    let mut valid = true;
    while offset < data.len() {
        match parse_adts_header(&data[offset..]) {
            Some((header_len, frame_len)) => {
                payload.extend_from_slice(&data[offset + header_len..offset + frame_len]);
                offset += frame_len;
            }
            None => {
                valid = false;
                break;
            }
        }
    }
    if valid && offset == data.len() && !payload.is_empty() {
        payload
    } else {
        data
    }
}

struct PcmToAacEncoder {
    transform: IMFTransform,
    pending_pcm: Vec<u8>,
    pending_start_100ns: Option<i64>,
    pending_timestamps: VecDeque<i64>,
    next_drain_timestamp: Option<i64>,
}

impl PcmToAacEncoder {
    fn new() -> Result<Self, String> {
        ensure_mf_started()?;
        let out_info = MFT_REGISTER_TYPE_INFO {
            guidMajorType: MFMediaType_Audio,
            guidSubtype: MFAudioFormat_AAC,
        };
        let mut ptr: *mut Option<IMFActivate> = std::ptr::null_mut();
        let mut count = 0u32;
        unsafe {
            MFTEnumEx(
                MFT_CATEGORY_AUDIO_ENCODER,
                MFT_ENUM_FLAG_SORTANDFILTER,
                None,
                Some(&out_info),
                &mut ptr,
                &mut count,
            )
        }
        .map_err(|e| e.to_string())?;
        let mut activates = Vec::new();
        if !ptr.is_null() {
            let slice = unsafe { std::slice::from_raw_parts(ptr, count as usize) };
            activates.extend(slice.iter().flatten().cloned());
            unsafe { CoTaskMemFree(Some(ptr.cast())) };
        }
        if activates.is_empty() {
            return Err("no AAC audio encoder found".to_string());
        }
        let mut last_err = String::new();
        for activate in &activates {
            match Self::try_activate(activate) {
                Ok(enc) => return Ok(enc),
                Err(e) => last_err = e,
            }
        }
        Err(format!(
            "failed to initialize AAC audio encoder: {last_err}"
        ))
    }

    fn try_activate(activate: &IMFActivate) -> Result<Self, String> {
        let transform: IMFTransform =
            unsafe { activate.ActivateObject() }.map_err(|e| e.to_string())?;
        // This encoder is driven synchronously; async activates would
        // need IMFAsyncCallback plumbing (see encode/mf_mft.rs). The
        // Microsoft AAC encoder does not implement GetAttributes
        // (E_NOTIMPL), so treat an unreadable attribute as not async
        // rather than failing activation of a known sync encoder.
        let is_async = unsafe { activate.GetUINT32(&MF_TRANSFORM_ASYNC) }
            .ok()
            .or_else(|| {
                unsafe { transform.GetAttributes() }
                    .ok()
                    .and_then(|attrs| unsafe { attrs.GetUINT32(&MF_TRANSFORM_ASYNC) }.ok())
            })
            .unwrap_or(0)
            != 0;
        if is_async {
            return Err("AAC encoder is async (MF_TRANSFORM_ASYNC); not supported".to_string());
        }
        let in_ty = mf_audio_type(&MFAudioFormat_PCM)?;
        mf_set_u32(&in_ty, &MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
        mf_set_u32(&in_ty, &MF_MT_AUDIO_BLOCK_ALIGNMENT, 4)?;
        mf_set_u32(
            &in_ty,
            &MF_MT_AUDIO_AVG_BYTES_PER_SECOND,
            AUDIO_SAMPLE_RATE_HZ * 4,
        )?;
        unsafe { transform.SetInputType(0, &in_ty, 0) }
            .map_err(|e| format!("SetInputType PCM AAC encoder: {e}"))?;
        // Start from the encoder's own output type: a hand-built type
        // is rejected by the Microsoft AAC encoder with
        // MF_E_ATTRIBUTENOTFOUND. MF_MT_AAC_PAYLOAD_TYPE 0 is raw AAC
        // and 1 is ADTS (Microsoft AAC Encoder docs); MP4 needs raw,
        // so prefer payload 0, 48 kHz stereo at 128 kbit/s.
        let mut best: Option<(u32, IMFMediaType)> = None;
        for idx in 0..256u32 {
            let avail = match unsafe { transform.GetOutputAvailableType(0, idx) } {
                Ok(ty) => ty,
                Err(_) => break,
            };
            let payload = mf_get_u32(&avail, &MF_MT_AAC_PAYLOAD_TYPE).unwrap_or(0);
            let score = (if payload == 0 { 100 } else { 0 })
                + (if mf_get_u32(&avail, &MF_MT_AUDIO_NUM_CHANNELS) == Some(2)
                    && mf_get_u32(&avail, &MF_MT_AUDIO_SAMPLES_PER_SECOND)
                        == Some(AUDIO_SAMPLE_RATE_HZ)
                {
                    10
                } else {
                    0
                })
                + (if mf_get_u32(&avail, &MF_MT_AVG_BITRATE) == Some(128_000) {
                    1
                } else {
                    0
                });
            if best.as_ref().is_none_or(|(bs, _)| score > *bs) {
                best = Some((score, avail));
            }
            if score == 111 {
                break;
            }
        }
        let out_ty = best
            .map(|(_, ty)| ty)
            .ok_or("AAC encoder returned no output types")?;
        if mf_get_u32(&out_ty, &MF_MT_AUDIO_NUM_CHANNELS) != Some(2) {
            let _ = mf_set_u32(&out_ty, &MF_MT_AUDIO_NUM_CHANNELS, 2);
        }
        if mf_get_u32(&out_ty, &MF_MT_AUDIO_SAMPLES_PER_SECOND) != Some(AUDIO_SAMPLE_RATE_HZ) {
            let _ = mf_set_u32(
                &out_ty,
                &MF_MT_AUDIO_SAMPLES_PER_SECOND,
                AUDIO_SAMPLE_RATE_HZ,
            );
        }
        if mf_get_u32(&out_ty, &MF_MT_AVG_BITRATE) != Some(128_000) {
            let _ = mf_set_u32(&out_ty, &MF_MT_AVG_BITRATE, 128_000);
        }
        unsafe { transform.SetOutputType(0, &out_ty, 0) }
            .map_err(|e| format!("SetOutputType AAC encoder: {e}"))?;
        Ok(Self {
            transform,
            pending_pcm: Vec::with_capacity(AAC_FRAME_BYTES),
            pending_start_100ns: None,
            pending_timestamps: VecDeque::new(),
            next_drain_timestamp: None,
        })
    }

    fn push_pcm(&mut self, pcm: &[u8], ts: i64) -> Result<Vec<(Vec<u8>, i64)>, String> {
        let mut outputs = Vec::new();
        let mut rest = pcm;
        while !rest.is_empty() {
            if self.pending_pcm.is_empty() {
                let offset = ((pcm.len() - rest.len()) / 4) as i64;
                self.pending_start_100ns =
                    Some(ts + (offset * 10_000_000) / AUDIO_SAMPLE_RATE_HZ as i64);
            }
            let take = (AAC_FRAME_BYTES - self.pending_pcm.len()).min(rest.len());
            self.pending_pcm.extend_from_slice(&rest[..take]);
            rest = &rest[take..];
            if self.pending_pcm.len() == AAC_FRAME_BYTES {
                let start = self.pending_start_100ns.take().unwrap_or(ts);
                let frame = std::mem::take(&mut self.pending_pcm);
                outputs.extend(self.encode(&frame, start)?);
            }
        }
        Ok(outputs)
    }

    fn encode(&mut self, pcm_frame: &[u8], ts: i64) -> Result<Vec<(Vec<u8>, i64)>, String> {
        let buffer: IMFMediaBuffer =
            unsafe { MFCreateMemoryBuffer(pcm_frame.len() as u32) }.map_err(|e| e.to_string())?;
        unsafe {
            let mut ptr: *mut u8 = std::ptr::null_mut();
            buffer
                .Lock(&mut ptr, None, None)
                .map_err(|e| e.to_string())?;
            if !ptr.is_null() {
                std::ptr::copy_nonoverlapping(pcm_frame.as_ptr(), ptr, pcm_frame.len());
            }
            buffer
                .SetCurrentLength(pcm_frame.len() as u32)
                .map_err(|e| e.to_string())?;
            let _ = buffer.Unlock();
        }
        let sample: IMFSample = unsafe { MFCreateSample() }.map_err(|e| e.to_string())?;
        unsafe {
            sample.AddBuffer(&buffer).map_err(|e| e.to_string())?;
            let _ = sample.SetSampleTime(ts);
            let _ = sample.SetSampleDuration(AAC_FRAME_DURATION_100NS);
            self.transform
                .ProcessInput(0, &sample, 0)
                .map_err(|e| e.to_string())?;
        }
        self.pending_timestamps.push_back(ts);
        self.pull_outputs()
    }

    fn finish(&mut self) -> Result<Vec<(Vec<u8>, i64)>, String> {
        let mut outputs = Vec::new();
        if !self.pending_pcm.is_empty() {
            self.pending_pcm.resize(AAC_FRAME_BYTES, 0);
            let start = self.pending_start_100ns.take().unwrap_or(0);
            let frame = std::mem::take(&mut self.pending_pcm);
            outputs.extend(self.encode(&frame, start)?);
        }
        let tr = &self.transform;
        unsafe {
            let _ = tr.ProcessMessage(MFT_MESSAGE_NOTIFY_END_OF_STREAM, 0);
            let _ = tr.ProcessMessage(MFT_MESSAGE_COMMAND_DRAIN, 0);
        }
        outputs.extend(self.pull_outputs()?);
        Ok(outputs)
    }

    fn pull_outputs(&mut self) -> Result<Vec<(Vec<u8>, i64)>, String> {
        let mut outputs = Vec::new();
        let mut stream_change_attempts = 0u32;
        loop {
            let sample: IMFSample = unsafe { MFCreateSample() }.map_err(|e| e.to_string())?;
            let buffer: IMFMediaBuffer =
                unsafe { MFCreateMemoryBuffer(8192) }.map_err(|e| e.to_string())?;
            unsafe { sample.AddBuffer(&buffer) }.map_err(|e| e.to_string())?;
            let mut out_buf = [MFT_OUTPUT_DATA_BUFFER {
                dwStreamID: 0,
                pSample: std::mem::ManuallyDrop::new(Some(sample)),
                dwStatus: 0,
                pEvents: std::mem::ManuallyDrop::new(None),
            }];
            let mut status = 0u32;
            let res = unsafe { self.transform.ProcessOutput(0, &mut out_buf, &mut status) };
            let extracted = unsafe { std::mem::ManuallyDrop::take(&mut out_buf[0].pSample) };
            let _events = unsafe { std::mem::ManuallyDrop::take(&mut out_buf[0].pEvents) };
            match res {
                Ok(()) => {
                    let Some(s) = extracted else { break };
                    let buf: IMFMediaBuffer =
                        unsafe { s.ConvertToContiguousBuffer() }.map_err(|e| e.to_string())?;
                    let mut ptr: *mut u8 = std::ptr::null_mut();
                    let mut cur = 0u32;
                    unsafe { buf.Lock(&mut ptr, None, Some(&mut cur)) }
                        .map_err(|e| e.to_string())?;
                    let data = if !ptr.is_null() && cur > 0 {
                        unsafe { std::slice::from_raw_parts(ptr, cur as usize) }.to_vec()
                    } else {
                        Vec::new()
                    };
                    unsafe {
                        let _ = buf.Unlock();
                    }
                    let data = strip_adts_headers(data);
                    if !data.is_empty() {
                        stream_change_attempts = 0;
                        outputs.push((data, self.take_output_timestamp()));
                    }
                }
                Err(e) if e.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => break,
                Err(e) if e.code() == MF_E_TRANSFORM_STREAM_CHANGE => {
                    stream_change_attempts += 1;
                    if stream_change_attempts > 3 {
                        return Err(format!(
                            "AAC encoder stream change persisted after {stream_change_attempts} attempts: {e}"
                        ));
                    }
                    let new_out =
                        unsafe { self.transform.GetOutputAvailableType(0, 0) }.map_err(|ge| {
                            format!("GetOutputAvailableType after AAC stream change: {ge}")
                        })?;
                    unsafe { self.transform.SetOutputType(0, &new_out, 0) }
                        .map_err(|se| format!("SetOutputType after AAC stream change: {se}"))?;
                }
                Err(e) => return Err(e.to_string()),
            }
        }
        Ok(outputs)
    }

    fn take_output_timestamp(&mut self) -> i64 {
        let ts = self
            .pending_timestamps
            .pop_front()
            .or(self.next_drain_timestamp)
            .unwrap_or(0);
        self.next_drain_timestamp = Some(ts + AAC_FRAME_DURATION_100NS);
        ts
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioSourceSpec {
    ProcessLoopbackInclude { pid: u32, track: TrackKind },
    DefaultMicrophone,
}

impl AudioSourceSpec {
    pub fn track_kind(self) -> TrackKind {
        match self {
            Self::ProcessLoopbackInclude { track, .. } => track,
            Self::DefaultMicrophone => TrackKind::AudioMic,
        }
    }
}

pub fn build_three_track_plan(
    game_pid: Option<u32>,
    discord_pid: Option<u32>,
    include_mic: bool,
    include_voice: bool,
) -> Vec<AudioSourceSpec> {
    let mut specs = Vec::new();
    if let Some(pid) = game_pid {
        specs.push(AudioSourceSpec::ProcessLoopbackInclude {
            pid,
            track: TrackKind::AudioGame,
        });
    }
    if include_mic {
        specs.push(AudioSourceSpec::DefaultMicrophone);
    }
    if include_voice && let Some(dpid) = discord_pid {
        specs.push(AudioSourceSpec::ProcessLoopbackInclude {
            pid: dpid,
            track: TrackKind::AudioVoice,
        });
    }
    specs
}

#[implement(IActivateAudioInterfaceCompletionHandler)]
struct ActivationCompletionHandler {
    event: HANDLE,
}

impl IActivateAudioInterfaceCompletionHandler_Impl for ActivationCompletionHandler_Impl {
    fn ActivateCompleted(
        &self,
        _activateoperation: windows_core::Ref<'_, IActivateAudioInterfaceAsyncOperation>,
    ) -> WinResult<()> {
        unsafe {
            let _ = SetEvent(self.event);
        }
        Ok(())
    }
}

pub struct WasapiTrackCapture {
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl WasapiTrackCapture {
    pub fn start(spec: AudioSourceSpec, tx: mpsc::Sender<EncodedPacket>) -> Result<Self, String> {
        let stop = Arc::new(AtomicBool::new(false));
        let stop_clone = Arc::clone(&stop);
        let handle = thread::Builder::new()
            .name(format!("exo-audio-{:?}", spec.track_kind()))
            .spawn(move || {
                let _ = run_audio_loop(spec, stop_clone, tx);
            })
            .map_err(|e| format!("spawn audio thread failed: {e}"))?;
        Ok(Self {
            stop,
            handle: Some(handle),
        })
    }

    pub fn stop(mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

impl Drop for WasapiTrackCapture {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

fn qpc_100ns() -> i64 {
    let mut counter = 0i64;
    let mut freq = 1i64;
    unsafe {
        let _ = QueryPerformanceCounter(&mut counter);
        let _ = QueryPerformanceFrequency(&mut freq);
    }
    ((counter as i128 * 10_000_000) / (freq.max(1) as i128)) as i64
}

fn activate_process_loopback_client(pid: u32, include: bool) -> Result<IAudioClient, String> {
    let event = unsafe { CreateEventW(None, true, false, None) }
        .map_err(|e| format!("CreateEventW failed: {e}"))?;
    let handler: IActivateAudioInterfaceCompletionHandler =
        ActivationCompletionHandler { event }.into();

    let mut params = AUDIOCLIENT_ACTIVATION_PARAMS {
        ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
        Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 {
            ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS {
                TargetProcessId: pid,
                ProcessLoopbackMode: if include {
                    PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE
                } else {
                    PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE
                },
            },
        },
    };

    let pv = PROPVARIANT {
        Anonymous: PROPVARIANT_0 {
            Anonymous: std::mem::ManuallyDrop::new(PROPVARIANT_0_0 {
                vt: VT_BLOB,
                wReserved1: 0,
                wReserved2: 0,
                wReserved3: 0,
                Anonymous: PROPVARIANT_0_0_0 {
                    blob: BLOB {
                        cbSize: std::mem::size_of::<AUDIOCLIENT_ACTIVATION_PARAMS>() as u32,
                        pBlobData: (&mut params as *mut AUDIOCLIENT_ACTIVATION_PARAMS).cast(),
                    },
                },
            }),
        },
    };

    let op = unsafe {
        ActivateAudioInterfaceAsync(
            VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK,
            &IAudioClient::IID,
            Some(&pv),
            &handler,
        )
    }
    .map_err(|e| {
        unsafe {
            let _ = CloseHandle(event);
        }
        format!("ActivateAudioInterfaceAsync(pid={pid}) failed: {e}")
    })?;

    let waited = unsafe { WaitForSingleObject(event, 3_000) };
    unsafe {
        let _ = CloseHandle(event);
    }
    if waited != WAIT_OBJECT_0 {
        return Err(format!("ActivateAudioInterfaceAsync(pid={pid}) timed out"));
    }

    let mut activate_hr = windows::core::HRESULT(0);
    let mut activated: Option<IUnknown> = None;
    unsafe { op.GetActivateResult(&mut activate_hr, &mut activated) }
        .map_err(|e| format!("GetActivateResult failed: {e}"))?;
    activate_hr
        .ok()
        .map_err(|e| format!("process loopback activate HRESULT failed: {e}"))?;

    let unk = activated.ok_or("process loopback returned null IAudioClient")?;
    unk.cast::<IAudioClient>()
        .map_err(|e| format!("cast IAudioClient failed: {e}"))
}

fn activate_default_mic_client() -> Result<IAudioClient, String> {
    let enumerator: IMMDeviceEnumerator =
        unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
            .map_err(|e| format!("CoCreateInstance MMDeviceEnumerator failed: {e}"))?;
    let device = unsafe { enumerator.GetDefaultAudioEndpoint(eCapture, eConsole) }
        .map_err(|e| format!("GetDefaultAudioEndpoint(eCapture) failed: {e}"))?;
    unsafe { device.Activate::<IAudioClient>(CLSCTX_ALL, None) }
        .map_err(|e| format!("IMMDevice::Activate(IAudioClient) failed: {e}"))
}

fn run_audio_loop(
    spec: AudioSourceSpec,
    stop: Arc<AtomicBool>,
    tx: mpsc::Sender<EncodedPacket>,
) -> Result<(), String> {
    let track = spec.track_kind();
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let res = run_audio_loop_inner(spec, stop, tx);
    if let Err(e) = &res {
        eprintln!("exo-capture: audio loop for {track:?} stopped: {e}");
    }
    unsafe { CoUninitialize() };
    res
}

fn run_audio_loop_inner(
    spec: AudioSourceSpec,
    stop: Arc<AtomicBool>,
    tx: mpsc::Sender<EncodedPacket>,
) -> Result<(), String> {
    let (client, is_loopback) = match spec {
        AudioSourceSpec::ProcessLoopbackInclude { pid, .. } => {
            (activate_process_loopback_client(pid, true)?, true)
        }
        AudioSourceSpec::DefaultMicrophone => (activate_default_mic_client()?, false),
    };

    let mut aac_encoder = PcmToAacEncoder::new()?;

    let format = WAVEFORMATEX {
        wFormatTag: 1,
        nChannels: 2,
        nSamplesPerSec: 48_000,
        nAvgBytesPerSec: 48_000 * 4,
        nBlockAlign: 4,
        wBitsPerSample: 16,
        cbSize: 0,
    };

    let stream_flags = if is_loopback {
        AUDCLNT_STREAMFLAGS_LOOPBACK
    } else {
        0
    };
    unsafe {
        client
            .Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                stream_flags,
                2_000_000,
                0,
                &format,
                None,
            )
            .map_err(|e| format!("IAudioClient::Initialize failed: {e}"))?;
    }
    let capture: IAudioCaptureClient = unsafe { client.GetService() }
        .map_err(|e| format!("IAudioClient::GetService(IAudioCaptureClient) failed: {e}"))?;
    unsafe { client.Start() }.map_err(|e| format!("IAudioClient::Start failed: {e}"))?;

    let track = spec.track_kind();
    let send = move |outputs: Vec<(Vec<u8>, i64)>| {
        for (data, timestamp_100ns) in outputs {
            let _ = tx.send(EncodedPacket {
                track,
                data,
                timestamp_100ns,
                duration_100ns: AAC_FRAME_DURATION_100NS,
                is_keyframe: true,
            });
        }
    };

    let bytes_per_frame = format.nBlockAlign as usize;
    let mut push_error_logged = false;

    while !stop.load(Ordering::Acquire) {
        let mut next_len = unsafe { capture.GetNextPacketSize() }.unwrap_or(0);
        if next_len == 0 {
            thread::sleep(Duration::from_millis(5));
            continue;
        }
        while next_len > 0 && !stop.load(Ordering::Acquire) {
            let mut data_ptr: *mut u8 = std::ptr::null_mut();
            let mut frames = 0u32;
            let mut flags = 0u32;
            if unsafe { capture.GetBuffer(&mut data_ptr, &mut frames, &mut flags, None, None) }
                .is_err()
            {
                break;
            }
            let byte_count = (frames as usize) * bytes_per_frame;
            let pcm = if (flags & (AUDCLNT_BUFFERFLAGS_SILENT.0 as u32)) != 0 || data_ptr.is_null()
            {
                vec![0u8; byte_count]
            } else {
                unsafe { std::slice::from_raw_parts(data_ptr, byte_count) }.to_vec()
            };
            unsafe {
                let _ = capture.ReleaseBuffer(frames);
            }
            match aac_encoder.push_pcm(&pcm, qpc_100ns()) {
                Ok(outputs) => send(outputs),
                Err(e) if !push_error_logged => {
                    push_error_logged = true;
                    eprintln!(
                        "exo-capture: AAC encode failed for {track:?} track, its audio may be missing: {e}"
                    );
                }
                Err(_) => {}
            }
            next_len = unsafe { capture.GetNextPacketSize() }.unwrap_or(0);
        }
    }

    match aac_encoder.finish() {
        Ok(outputs) => send(outputs),
        Err(e) => {
            eprintln!(
                "exo-capture: AAC encoder finish failed for {track:?} track, its audio may be missing: {e}"
            );
        }
    }

    unsafe {
        let _ = client.Stop();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn three_track_plan_isolates_game_mic_and_discord_voice() {
        let plan = build_three_track_plan(Some(4242), Some(9090), true, true);
        assert_eq!(plan.len(), 3);
        assert_eq!(
            plan[0],
            AudioSourceSpec::ProcessLoopbackInclude {
                pid: 4242,
                track: TrackKind::AudioGame
            }
        );
        assert_eq!(plan[1], AudioSourceSpec::DefaultMicrophone);
        assert_eq!(
            plan[2],
            AudioSourceSpec::ProcessLoopbackInclude {
                pid: 9090,
                track: TrackKind::AudioVoice
            }
        );

        let no_discord = build_three_track_plan(Some(4242), None, false, true);
        assert_eq!(
            no_discord,
            vec![AudioSourceSpec::ProcessLoopbackInclude {
                pid: 4242,
                track: TrackKind::AudioGame
            }]
        );
        assert!(build_three_track_plan(None, None, false, true).is_empty());
    }

    fn adts_frame(payload: &[u8], protection_absent: bool) -> Vec<u8> {
        let frame_len = (if protection_absent { 7 } else { 9 }) + payload.len();
        let mut frame = vec![
            0xFF,
            if protection_absent { 0xF1 } else { 0xF0 },
            0x50,
            0x40 | (((frame_len >> 11) & 0x3) as u8),
            ((frame_len >> 3) & 0xFF) as u8,
            (((frame_len & 0x7) << 5) as u8) | 0x1F,
            0xFC,
        ];
        if !protection_absent {
            frame.extend([0, 0]);
        }
        frame.extend_from_slice(payload);
        frame
    }

    #[test]
    fn strip_adts_headers_removes_adts_and_keeps_raw() {
        let payload = [1u8, 2, 3, 4, 5];
        assert_eq!(
            strip_adts_headers(adts_frame(&payload, true)),
            payload.to_vec()
        );
        assert_eq!(
            strip_adts_headers(adts_frame(&payload, false)),
            payload.to_vec()
        );
        let mut joined = adts_frame(&payload, true);
        joined.extend(adts_frame(&payload, true));
        let mut expected = payload.to_vec();
        expected.extend_from_slice(&payload);
        assert_eq!(strip_adts_headers(joined), expected);
        let raw = vec![0x00, 0x11, 0x22];
        assert_eq!(strip_adts_headers(raw.clone()), raw);
        let truncated = vec![0xFF, 0xF1, 0x50];
        assert_eq!(strip_adts_headers(truncated.clone()), truncated);
    }

    #[test]
    fn mf_aac_encoder_turns_buffered_pcm_into_aac_frames() {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let mut encoder = match PcmToAacEncoder::new() {
            Ok(enc) => enc,
            Err(err) => {
                eprintln!("skipping AAC encoder test, no encoder available: {err}");
                unsafe { CoUninitialize() };
                return;
            }
        };
        let mut pkts: Vec<(Vec<u8>, i64)> = Vec::new();
        for packet_index in 0..4i64 {
            let pcm: Vec<u8> = (0..1200 * 4).map(|i| ((i * 37) % 251) as u8).collect();
            pkts.extend(
                encoder
                    .push_pcm(&pcm, packet_index * 250_000)
                    .expect("aac encode"),
            );
        }
        pkts.extend(encoder.finish().expect("aac drain"));
        unsafe { CoUninitialize() };
        assert!(pkts.len() >= 4);
        assert_eq!(pkts[0].1, 0);
        assert!(pkts.windows(2).all(|w| w[1].1 > w[0].1));
        assert!(
            pkts.iter()
                .all(|(data, _)| !data.is_empty() && data.len() < AAC_FRAME_BYTES)
        );
        assert!(
            pkts.iter()
                .all(|(data, _)| !starts_with_adts_syncword(data)),
            "AAC output must be raw for MP4 (no ADTS syncword), first packet starts {:02x?}",
            pkts[0].0.iter().take(4).collect::<Vec<_>>()
        );
    }
}
