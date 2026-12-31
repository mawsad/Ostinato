/// 16 кГц, 16-бит моно PCM (стандарт для MFCC / распознавания речи)
pub const VOICE_SAMPLE_RATE: u32 = 16_000;
pub const MIC_CHUNK_SAMPLES: usize = 512; // 32 мс на блок

/// Список микрофонов Windows (индекс устройства waveIn + читаемое имя)
#[cfg(target_os = "windows")]
pub fn list_audio_input_devices() -> Vec<(u32, String)> {
    #[repr(C)]
    struct WaveInCapsW {
        w_mid: u16,
        w_pid: u16,
        v_driver_version: u32,
        sz_pname: [u16; 32],
        dw_formats: u32,
        w_channels: u16,
        w_reserved1: u16,
    }

    #[link(name = "winmm")]
    extern "system" {
        fn waveInGetNumDevs() -> u32;
        fn waveInGetDevCapsW(u_device_id: usize, pwic: *mut WaveInCapsW, cbwic: u32) -> u32;
    }

    let mut out = Vec::new();
    unsafe {
        let n = waveInGetNumDevs();
        for i in 0..n.min(32) {
            let mut caps = WaveInCapsW {
                w_mid: 0,
                w_pid: 0,
                v_driver_version: 0,
                sz_pname: [0u16; 32],
                dw_formats: 0,
                w_channels: 0,
                w_reserved1: 0,
            };
            if waveInGetDevCapsW(i as usize, &mut caps, std::mem::size_of::<WaveInCapsW>() as u32) == 0 {
                let end = caps.sz_pname.iter().position(|&c| c == 0).unwrap_or(caps.sz_pname.len());
                let name = String::from_utf16_lossy(&caps.sz_pname[..end]).trim().to_string();
                if !name.is_empty() {
                    out.push((i, name));
                }
            }
        }
    }
    out
}

#[cfg(not(target_os = "windows"))]
pub fn list_audio_input_devices() -> Vec<(u32, String)> {
    Vec::new()
}

#[cfg(target_os = "windows")]
mod imp {
    use super::{MIC_CHUNK_SAMPLES, VOICE_SAMPLE_RATE};
    use std::ffi::c_void;

    const WAVE_FORMAT_PCM: u16 = 1;
    const WAVE_MAPPER: u32 = 0xFFFF_FFFF;
    const CALLBACK_EVENT: u32 = 0x0005_0000;
    const WHDR_DONE: u32 = 0x0000_0001;
    const NUM_BUFS: usize = 6;

    #[repr(C, packed)]
    struct WaveFormatEx {
        w_format_tag: u16,
        n_channels: u16,
        n_samples_per_sec: u32,
        n_avg_bytes_per_sec: u32,
        n_block_align: u16,
        w_bits_per_sample: u16,
        cb_size: u16,
    }

    #[repr(C)]
    struct WaveHdr {
        lp_data: *mut u8,
        dw_buffer_length: u32,
        dw_bytes_recorded: u32,
        dw_user: usize,
        dw_flags: u32,
        dw_loops: u32,
        lp_next: *mut WaveHdr,
        reserved: usize,
    }

    #[link(name = "winmm")]
    extern "system" {
        fn waveInOpen(
            phwi: *mut isize,
            u_device_id: u32,
            pwfx: *const WaveFormatEx,
            dw_callback: usize,
            dw_instance: usize,
            fdw_open: u32,
        ) -> u32;
        fn waveInPrepareHeader(hwi: isize, pwh: *mut WaveHdr, cbwh: u32) -> u32;
        fn waveInUnprepareHeader(hwi: isize, pwh: *mut WaveHdr, cbwh: u32) -> u32;
        fn waveInAddBuffer(hwi: isize, pwh: *mut WaveHdr, cbwh: u32) -> u32;
        fn waveInStart(hwi: isize) -> u32;
        fn waveInReset(hwi: isize) -> u32;
        fn waveInClose(hwi: isize) -> u32;
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn CreateEventW(
            lp_event_attributes: *const c_void,
            b_manual_reset: i32,
            b_initial_state: i32,
            lp_name: *const u16,
        ) -> isize;
        fn WaitForSingleObject(h_handle: isize, dw_milliseconds: u32) -> u32;
        fn CloseHandle(h_object: isize) -> i32;
    }

    /// Безопасная обёртка над Win32 waveIn: закреплённые в куче буферы + гарантированный teardown в Drop.
    pub struct WinMicCapture {
        hwi: isize,
        h_event: isize,
        headers: Vec<Box<WaveHdr>>,
        buffers: Vec<Box<[i16; MIC_CHUNK_SAMPLES]>>,
    }

    impl WinMicCapture {
        pub fn open(device_id: Option<u32>) -> Result<Self, String> {
            let dev = device_id.unwrap_or(WAVE_MAPPER);
            let wfx = WaveFormatEx {
                w_format_tag: WAVE_FORMAT_PCM,
                n_channels: 1,
                n_samples_per_sec: VOICE_SAMPLE_RATE,
                n_avg_bytes_per_sec: VOICE_SAMPLE_RATE * 2,
                n_block_align: 2,
                w_bits_per_sample: 16,
                cb_size: 0,
            };

            let h_event = unsafe { CreateEventW(std::ptr::null(), 0, 0, std::ptr::null()) };
            if h_event == 0 {
                return Err("Не удалось создать событие микрофона".into());
            }

            let mut hwi: isize = 0;
            let open_res = unsafe {
                waveInOpen(
                    &mut hwi,
                    dev,
                    &wfx,
                    h_event as usize,
                    0,
                    CALLBACK_EVENT,
                )
            };
            if open_res != 0 || hwi == 0 {
                unsafe {
                    CloseHandle(h_event);
                }
                return Err(format!("Микрофон недоступен (код WinMM {})", open_res));
            }

            let mut buffers: Vec<Box<[i16; MIC_CHUNK_SAMPLES]>> = Vec::with_capacity(NUM_BUFS);
            let mut headers: Vec<Box<WaveHdr>> = Vec::with_capacity(NUM_BUFS);
            let hdr_sz = std::mem::size_of::<WaveHdr>() as u32;
            let byte_len = (MIC_CHUNK_SAMPLES * 2) as u32;

            for _ in 0..NUM_BUFS {
                let mut buf = Box::new([0i16; MIC_CHUNK_SAMPLES]);
                let data_ptr = buf.as_mut_ptr() as *mut u8;
                let mut hdr = Box::new(WaveHdr {
                    lp_data: data_ptr,
                    dw_buffer_length: byte_len,
                    dw_bytes_recorded: 0,
                    dw_user: 0,
                    dw_flags: 0,
                    dw_loops: 0,
                    lp_next: std::ptr::null_mut(),
                    reserved: 0,
                });
                let prep = unsafe { waveInPrepareHeader(hwi, hdr.as_mut(), hdr_sz) };
                if prep != 0 {
                    // Очищаем уже подготовленные буферы и закрываем устройство
                    unsafe {
                        waveInReset(hwi);
                        for old_h in &mut headers {
                            waveInUnprepareHeader(hwi, old_h.as_mut(), hdr_sz);
                        }
                        waveInClose(hwi);
                        CloseHandle(h_event);
                    }
                    return Err(format!("Ошибка буфера микрофона ({})", prep));
                }
                let add = unsafe { waveInAddBuffer(hwi, hdr.as_mut(), hdr_sz) };
                if add != 0 {
                    unsafe {
                        waveInReset(hwi);
                        waveInUnprepareHeader(hwi, hdr.as_mut(), hdr_sz);
                        for old_h in &mut headers {
                            waveInUnprepareHeader(hwi, old_h.as_mut(), hdr_sz);
                        }
                        waveInClose(hwi);
                        CloseHandle(h_event);
                    }
                    return Err(format!("Ошибка очереди микрофона ({})", add));
                }
                buffers.push(buf);
                headers.push(hdr);
            }

            let st = unsafe { waveInStart(hwi) };
            if st != 0 {
                unsafe {
                    waveInReset(hwi);
                    for h in &mut headers {
                        waveInUnprepareHeader(hwi, h.as_mut(), hdr_sz);
                    }
                    waveInClose(hwi);
                    CloseHandle(h_event);
                }
                return Err(format!("Не удалось запустить запись с микрофона ({})", st));
            }

            Ok(Self {
                hwi,
                h_event,
                headers,
                buffers,
            })
        }

        /// Ждёт очередной заполненный блок (до `timeout_ms` мс) и дописывает нормализованные сэмплы (-1.0..1.0) в `out`.
        pub fn read_available(&mut self, timeout_ms: u32, out: &mut Vec<f32>) -> usize {
            let mut got = 0usize;
            let hdr_sz = std::mem::size_of::<WaveHdr>() as u32;

            let drain_ready = |headers: &mut [Box<WaveHdr>], buffers: &[Box<[i16; MIC_CHUNK_SAMPLES]>], hwi: isize, out: &mut Vec<f32>| -> usize {
                let mut cnt = 0usize;
                for (hdr, buf) in headers.iter_mut().zip(buffers.iter()) {
                    if (hdr.dw_flags & WHDR_DONE) != 0 {
                        let samples = (hdr.dw_bytes_recorded as usize / 2).min(MIC_CHUNK_SAMPLES);
                        for &s in &buf[..samples] {
                            out.push(s as f32 / 32768.0);
                        }
                        cnt += samples;
                        hdr.dw_bytes_recorded = 0;
                        hdr.dw_flags &= !WHDR_DONE;
                        unsafe {
                            let _ = waveInAddBuffer(hwi, hdr.as_mut(), hdr_sz);
                        }
                    }
                }
                cnt
            };

            got += drain_ready(&mut self.headers, &self.buffers, self.hwi, out);
            if got == 0 && timeout_ms > 0 {
                unsafe {
                    WaitForSingleObject(self.h_event, timeout_ms);
                }
                got += drain_ready(&mut self.headers, &self.buffers, self.hwi, out);
            }
            got
        }
    }

    impl Drop for WinMicCapture {
        fn drop(&mut self) {
            let hdr_sz = std::mem::size_of::<WaveHdr>() as u32;
            unsafe {
                waveInReset(self.hwi);
                for hdr in &mut self.headers {
                    let _ = waveInUnprepareHeader(self.hwi, hdr.as_mut(), hdr_sz);
                }
                let _ = waveInClose(self.hwi);
                if self.h_event != 0 {
                    CloseHandle(self.h_event);
                }
            }
        }
    }
}

#[cfg(not(target_os = "windows"))]
mod imp {
    pub struct WinMicCapture;
    impl WinMicCapture {
        pub fn open(_device_id: Option<u32>) -> Result<Self, String> {
            Err("Захват микрофона поддерживается на Windows".into())
        }
        pub fn read_available(&mut self, timeout_ms: u32, _out: &mut Vec<f32>) -> usize {
            std::thread::sleep(std::time::Duration::from_millis(timeout_ms as u64));
            0
        }
    }
}

pub use imp::WinMicCapture;
