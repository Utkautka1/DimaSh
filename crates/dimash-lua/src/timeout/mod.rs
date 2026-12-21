//! Watchdog для ограничения долгих Lua-вызовов интерактивных провайдеров.

use std::time::{Duration, Instant};

use crate::error::{LuaError, LuaErrorCode, LuaResult};

/// Инструкция и/или длительность, после которых выполнение прекращается; ноль отключает предел.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TimeoutConfig {
    /// Максимальное число исполненных инструкций; `0` отключает этот предел.
    pub max_instructions: u64,
    /// Максимальное время исполнения; `None` отключает временной предел.
    pub duration: Option<Duration>,
}

impl Default for TimeoutConfig {
    fn default() -> Self {
        Self::disabled()
    }
}

impl TimeoutConfig {
    /// Создаёт отключённую конфигурацию watchdog.
    pub const fn disabled() -> Self {
        Self {
            max_instructions: 0,
            duration: None,
        }
    }

    /// Ограничивает вызов числом инструкций.
    pub const fn with_max_instructions(max_instructions: u64) -> Self {
        Self {
            max_instructions,
            duration: None,
        }
    }

    /// Ограничивает вызов временем.
    pub const fn with_duration(duration: Duration) -> Self {
        Self {
            max_instructions: 0,
            duration: Some(duration),
        }
    }

    /// Включён ли хотя бы один предел.
    pub const fn is_enabled(self) -> bool {
        self.max_instructions > 0 || self.duration.is_some()
    }
}

/// Счётчик выполнения, проверяющий лимит инструкций и монотонный дедлайн.
#[derive(Debug, Clone)]
pub struct Watchdog {
    config: TimeoutConfig,
    started: Option<Instant>,
    instructions: u64,
}

impl Watchdog {
    /// Создаёт выключенный watchdog для вызовов без интерактивного ограничения.
    pub const fn disabled() -> Self {
        Self {
            config: TimeoutConfig::disabled(),
            started: None,
            instructions: 0,
        }
    }

    /// Запускает watchdog с новым временем начала.
    pub fn start(config: TimeoutConfig) -> Self {
        Self {
            config,
            started: config.duration.map(|_| Instant::now()),
            instructions: 0,
        }
    }

    /// Увеличивает счётчик и возвращает `Timeout`, если превышен любой предел.
    pub fn tick(&mut self) -> LuaResult<()> {
        self.instructions = self.instructions.saturating_add(1);
        if self.exceeded_instructions() || self.exceeded_deadline() {
            return Err(LuaError::new(
                LuaErrorCode::Timeout,
                "Lua execution timed out",
            ));
        }
        Ok(())
    }

    fn exceeded_instructions(&self) -> bool {
        self.config.max_instructions > 0 && self.instructions > self.config.max_instructions
    }

    fn exceeded_deadline(&self) -> bool {
        self.started
            .zip(self.config.duration)
            .is_some_and(|(start, limit)| start.elapsed() >= limit)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enforces_instruction_limit() {
        let mut watchdog = Watchdog::start(TimeoutConfig::with_max_instructions(1));
        assert!(watchdog.tick().is_ok());
        assert_eq!(
            watchdog.tick().err().map(|error| error.code),
            Some(LuaErrorCode::Timeout)
        );
    }

    #[test]
    fn disabled_watchdog_accepts_ticks() {
        let mut watchdog = Watchdog::start(TimeoutConfig::disabled());
        assert!(watchdog.tick().is_ok());
    }
}
