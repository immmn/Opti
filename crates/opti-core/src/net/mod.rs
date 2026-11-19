//! «Мережа»: сторож з'єднання (чистий автомат), журнал обривів і відкат виправлень Wi-Fi.
//!
//! Тут немає жодного звернення до мережі: пінги, події WLAN і перепідключення робить оболонка,
//! а сюди приходять лише їхні результати.

pub mod advice;
pub mod dns;
pub mod fixes;
pub mod graph;
pub mod journal;
pub mod speedtest;
pub mod watch;
