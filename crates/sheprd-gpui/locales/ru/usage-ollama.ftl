# Использование плана Ollama в панели использования.

## Настройка: где взять каждое значение, которое читает провайдер. Имена
## настроек, переменные окружения, URL, имена cookie и заголовков, а также
## собственные пути меню сервиса оставлены как есть.

usage-ollama-setting-cookie = Сессия браузера ollama.com, нужна для квоты. Войдите на https://ollama.com/signin, откройте Developer Tools → Application → Cookies → https://ollama.com, скопируйте cookie сессии (wos-session или __Secure-session на старых входах) и вставьте её как "name=value".
usage-ollama-setting-api-key = API-ключ Ollama с https://ollama.com/settings/keys. Он только подтверждает доступ: Ollama показывает квоту на своём сайте, а не через API.

## Отчёт: окна использования со страницы Plan & Billing или, при API-ключе,
## сколько облачных моделей он может использовать. Ollama Cloud — название
## продукта, а название плана оставлено как на странице.

# Окно, которое старые страницы показывали вместо session.
usage-ollama-hourly = За час
# Строка плана: отчёт получен по API-ключу.
usage-ollama-api-key = API-ключ
# Сколько облачных моделей доступно этому ключу.
usage-ollama-models = Модели
