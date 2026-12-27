# Использование плана Gemini в панели использования.

## Настройка: где взять каждое значение, которое читает провайдер. Имена
## настроек, переменные окружения, URL, имена cookie и заголовков, а также
## собственные пути меню сервиса оставлены как есть.

usage-gemini-setting-client-id = OAuth client id Gemini CLI, используемый для обновления истёкшего входа. Обычно находится в установленном CLI (OAUTH_CLIENT_ID в @google/gemini-cli-core/dist/src/code_assist/oauth2.js); задавайте его только если CLI нет в PATH хоста.
usage-gemini-setting-client-secret = Соответствующий OAUTH_CLIENT_SECRET из того же файла.

## Отчёт: дневная квота каждого семейства моделей и оставшаяся доля каждой
## модели. Имена моделей и семейств, такие как gemini-2.5-pro или Flash
## Lite, а также название платного тарифа оставлены как их отправляет Google.

# Строка плана для тарифов Code Assist.
usage-gemini-paid = Платный
usage-gemini-workspace = Рабочее пространство
usage-gemini-free = Бесплатный
usage-gemini-legacy = Устаревший
usage-gemini-models = Модели
# $percent — оставшаяся доля квоты модели, например 40.
usage-gemini-left = Осталось { $percent }%
