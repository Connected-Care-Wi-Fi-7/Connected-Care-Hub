//! Align independent CSI streams before fitting a window.

use std::collections::VecDeque;

use cc_core::{CsiFrame, CsiPoll, CsiSource};
use num_complex::Complex64;

use crate::Error;

pub(crate) struct Receiver {
    id: String,
    chains: [usize; 2],
    source: Box<dyn CsiSource>,
    pending: Option<CsiFrame>,
    ended: bool,
    packets: VecDeque<Option<Vec<Complex64>>>,
}

impl Receiver {
    pub fn new(id: String, chains: [usize; 2], source: Box<dyn CsiSource>) -> Self {
        Self {
            id,
            chains,
            source,
            pending: None,
            ended: false,
            packets: VecDeque::new(),
        }
    }

    // Hold one packet per receiver. Pending from another source must never
    // cause us to consume this packet twice or step past it.
    fn ready(&mut self, time_ns: u64) -> Result<bool, Error> {
        if self.pending.is_some() || self.ended {
            return Ok(true);
        }
        match self.source.poll_frame()? {
            CsiPoll::Pending => return Ok(false),
            CsiPoll::EndOfStream => self.ended = true,
            CsiPoll::Frame(frame) => {
                if frame.captured_at_ns < time_ns {
                    return Err(Error::Timing(self.id.clone(), frame.captured_at_ns));
                }
                self.pending = Some(frame);
            }
        }
        Ok(true)
    }

    fn packet(&mut self, time_ns: u64) -> Result<Option<Vec<Complex64>>, Error> {
        let Some(frame) = self.pending.take_if(|f| f.captured_at_ns == time_ns) else {
            return Ok(None);
        };
        let layout = &self.source.session().layout;
        frame.csi.validate_for(layout).map_err(Error::Invalid)?;
        let tones = layout.subcarrier_indices.len();
        let mut values = Vec::with_capacity(2 * tones);
        for chain in self.chains {
            for tone in 0..tones {
                let Some(Some(value)) = frame.csi.get(layout, 0, chain, tone) else {
                    return Ok(None);
                };
                let sample = Complex64::new(value.real, value.imaginary);
                if !sample.is_finite() {
                    return Err(Error::Invalid("non-finite CSI coefficient"));
                }
                values.push(sample);
            }
        }
        Ok(Some(values))
    }

    /// A gap invalidates this receiver's window until it slides out.
    pub fn window(&self) -> Option<Vec<Complex64>> {
        let mut samples = Vec::new();
        for packet in &self.packets {
            samples.extend_from_slice(packet.as_ref()?);
        }
        Some(samples)
    }
}

pub(crate) enum Step {
    Pending,
    Buffered,
    Window { midpoint_ns: u64, end_ns: u64 },
    End,
}

pub(crate) struct SimAdapter {
    pub receivers: Vec<Receiver>,
    rate: u64,
    index: u64,
    window: u64,
    hop: u64,
}

impl SimAdapter {
    pub fn new(receivers: Vec<Receiver>, rate: u64, window: u64) -> Self {
        Self {
            receivers,
            rate,
            index: 0,
            window,
            hop: (rate as f64 / 20.0).round_ties_even() as u64,
        }
    }

    fn timestamp(&self, index: u64) -> u64 {
        // Match cc-sim's integer division without accumulating fractional ns.
        (u128::from(index) * 1_000_000_000 / u128::from(self.rate)) as u64
    }

    pub fn poll(&mut self) -> Result<Step, Error> {
        let time_ns = self.timestamp(self.index);
        for receiver in &mut self.receivers {
            if !receiver.ready(time_ns)? {
                return Ok(Step::Pending);
            }
            if let Some(frame) = &receiver.pending {
                // A later valid slot implies packet loss. A time between slots
                // needs clock alignment before it can enter a uniform window.
                let slot = (u128::from(frame.captured_at_ns) * u128::from(self.rate))
                    .div_ceil(1_000_000_000);
                if slot * 1_000_000_000 / u128::from(self.rate) != u128::from(frame.captured_at_ns)
                {
                    return Err(Error::Timing(receiver.id.clone(), frame.captured_at_ns));
                }
            }
        }
        if self.receivers.iter().all(|r| r.ended) {
            return Ok(Step::End);
        }
        for receiver in &mut self.receivers {
            let packet = receiver.packet(time_ns)?;
            if receiver.packets.len() == self.window as usize {
                receiver.packets.pop_front();
            }
            receiver.packets.push_back(packet);
        }

        self.index += 1;
        if self.index < self.window || !(self.index - self.window).is_multiple_of(self.hop) {
            return Ok(Step::Buffered);
        }
        Ok(Step::Window {
            midpoint_ns: self.timestamp(self.index - 1 - self.window / 2),
            end_ns: time_ns,
        })
    }
}

#[cfg(test)]
mod tests;
