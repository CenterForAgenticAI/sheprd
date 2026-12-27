# Использование плана Manus в панели использования.

## Настройка: где взять каждое значение, которое читает провайдер. Имена
## настроек, переменные окружения, URL, имена cookie и заголовков, а также
## собственные пути меню сервиса оставлены как есть.

usage-manus-setting-session-token = Войдите на https://manus.im, откройте Developer Tools > Application > Cookies > https://manus.im и скопируйте значение cookie session_id (только значение, без "session_id="). Не нужно, если Manus указан в show_providers и вы вошли в Chrome или Safari.
usage-manus-setting-cookie = Вместо session_token — целиком заголовок Cookie manus.im, содержащий session_id, в формате "session_id=value; …".

## Отчёт: баланс кредитов, месячные кредиты плана и кредиты, которые
## обновляются с интервалом сервиса. Название интервала (например Daily)
## оставлено как его отправляет сервис.

usage-manus-monthly-credits = Месячные кредиты
usage-manus-daily-refresh = Ежедневное обновление
usage-manus-free = Бесплатный
usage-manus-monthly = Ежемесячно
# Обновляемые кредиты, когда сервис не указывает интервал.
usage-manus-refresh = Обновление
# $left кредитов осталось из $total, оба значения — количества, например 3,000 и 4,000.
usage-manus-left-of = { $left } из { $total }
usage-manus-balance = Баланс
usage-manus-credits = Кредиты
