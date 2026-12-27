# Использование плана Deepgram в панели использования.

## Настройка: где взять каждое значение, которое читает провайдер. Имена
## настроек, переменные окружения, URL, имена cookie и заголовков, а также
## собственные пути меню сервиса оставлены как есть.

usage-deepgram-setting-api-key = API-ключ Deepgram с правом usage:read, созданный в Deepgram Console (https://console.deepgram.com) в разделе API Keys.
usage-deepgram-setting-project-id = Необязательно. UUID проекта из Deepgram Console. Оставьте пустым, чтобы суммировать использование по всем проектам, доступным ключу.
usage-deepgram-setting-base-url = Необязательно. HTTPS URL API для прокси. По умолчанию https://api.deepgram.com/v1.

## Отчёт: использование, суммированное по проектам ключа. Имена проектов
## оставлены как их отправляет Deepgram.

usage-deepgram-no-projects = Нет проектов
# Строка плана для ключа, который видит один проект; $project — его имя.
usage-deepgram-project = Проект: { $project }
# Строка плана для ключа, который видит несколько проектов; $count — их количество.
usage-deepgram-projects = { $count ->
       *[other] Проектов: { $count }
    }
usage-deepgram-usage-summary = Сводка использования
usage-deepgram-requests = Запросы
usage-deepgram-audio = Аудио
# $hours — часы расшифрованного аудио, например 1.8; $billable — часы к оплате,
# например 2.5.
usage-deepgram-audio-hours = { $hours } ч · к оплате { $billable }
usage-deepgram-agent-hours = Часы агента
usage-deepgram-tokens = Токены
usage-deepgram-tts-characters = Символы TTS
usage-deepgram-period = Период
# $start и $end — даты, например 2026-05-20 и 2026-06-30.
usage-deepgram-period-range = { $start } — { $end }
