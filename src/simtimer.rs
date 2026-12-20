//! Měření času výpočetních průchodů simulací na GPU (časová razítka, asynchronní čtení).

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

pub struct SimTimer {
    qs: wgpu::QuerySet,
    resolve: wgpu::Buffer,
    read: wgpu::Buffer,
    /// 0 volno, 1 čeká na mapování, 2 přečteno
    state: Arc<AtomicU32>,
    period_ns: f32,
    pending: bool,
    /// vyhlazený čas (ms)
    pub ms: f32,
}

impl SimTimer {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Option<SimTimer> {
        if !device.features().contains(wgpu::Features::TIMESTAMP_QUERY) {
            return None;
        }
        Some(SimTimer {
            qs: device.create_query_set(&wgpu::QuerySetDescriptor { label: Some("sim cas"), ty: wgpu::QueryType::Timestamp, count: 2 }),
            resolve: device.create_buffer(&wgpu::BufferDescriptor { label: None, size: 16, usage: wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC, mapped_at_creation: false }),
            read: device.create_buffer(&wgpu::BufferDescriptor { label: None, size: 16, usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false }),
            state: Default::default(),
            period_ns: queue.get_timestamp_period(),
            pending: false,
            ms: 0.0,
        })
    }

    /// Časová razítka pro výpočetní průchod (jen když předchozí měření už bylo přečteno).
    pub fn writes(&mut self) -> Option<wgpu::ComputePassTimestampWrites<'_>> {
        self.collect();
        if self.state.load(Ordering::Acquire) != 0 {
            return None;
        }
        self.pending = true;
        Some(wgpu::ComputePassTimestampWrites { query_set: &self.qs, beginning_of_pass_write_index: Some(0), end_of_pass_write_index: Some(1) })
    }

    /// Po průchodu: přenést výsledek do čitelného bufferu.
    pub fn resolve(&self, enc: &mut wgpu::CommandEncoder) {
        if self.pending {
            enc.resolve_query_set(&self.qs, 0..2, &self.resolve, 0);
            enc.copy_buffer_to_buffer(&self.resolve, 0, &self.read, 0, 16);
        }
    }

    /// Po odeslání: požádat o namapování.
    pub fn submitted(&mut self) {
        if !self.pending {
            return;
        }
        self.pending = false;
        self.state.store(1, Ordering::Release);
        let st = self.state.clone();
        self.read.slice(..).map_async(wgpu::MapMode::Read, move |r| st.store(if r.is_ok() { 2 } else { 0 }, Ordering::Release));
    }

    fn collect(&mut self) {
        if self.state.load(Ordering::Acquire) != 2 {
            return;
        }
        if let Ok(v) = self.read.slice(..).get_mapped_range() {
            let t: &[u64] = bytemuck::cast_slice(&v);
            let ms = t[1].saturating_sub(t[0]) as f32 * self.period_ns / 1.0e6;
            if ms > 0.0 && ms < 500.0 {
                self.ms += (ms - self.ms) * if self.ms > 0.0 { 0.1 } else { 1.0 };
            }
        }
        self.read.unmap();
        self.state.store(0, Ordering::Release);
    }
}
