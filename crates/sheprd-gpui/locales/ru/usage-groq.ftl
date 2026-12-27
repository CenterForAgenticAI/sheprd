# Использование плана Groq в панели использования.

## Настройка: где взять каждое значение, которое читает провайдер. Имена
## настроек, переменные окружения, URL, имена cookie и заголовков, а также
## собственные пути меню сервиса оставлены как есть.

usage-groq-setting-api-key = Enterprise API-ключ GroqCloud с https://console.groq.com/keys. Читать метрики Prometheus могут только организации Enterprise.
usage-groq-setting-base-url = Необязательно. Базовый HTTPS URL API для приватного шлюза. По умолчанию https://api.groq.com/v1.

## Отчёт: скорость запросов и токенов за последние пять минут из метрик
## Prometheus GroqCloud — это функция уровня Enterprise.

# Строка плана: откуда берутся показатели.
usage-groq-prometheus = Метрики Prometheus
usage-groq-last-5-minutes = Последние 5 минут
usage-groq-requests = Запросов / мин
usage-groq-tokens = Токенов / мин
usage-groq-cache-hits = Попаданий в кэш / мин
usage-groq-metrics = Метрики
usage-groq-unavailable = Недоступно
# Почему ключ не уровня Enterprise не показывает показатели.
usage-groq-enterprise-only = Метрики Prometheus требуют ключ GroqCloud Enterprise
