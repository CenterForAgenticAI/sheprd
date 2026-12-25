# Использование плана TypeSafe в панели использования.

## Настройка: где взять каждое значение, которое читает провайдер. Имена
## настроек, переменные окружения, URL, имена cookie и заголовков, а также
## собственные пути меню сервиса оставлены как есть.

usage-typesafe-setting-cookie = Войдите на https://console.typesafe.ai/settings/billing, откройте Developer Tools > Application > Cookies > https://console.typesafe.ai и скопируйте все cookie оттуда одним заголовком "name=value; name2=value2". Inference API-ключ здесь не подходит.

## Отчёт: баланс, расход за расчётный цикл и активные кредитные гранты.
## Названия плана и цикла оставлены как их отправляет Typesafe.

usage-typesafe-balance = Баланс
usage-typesafe-spent = Потрачено
# $cycle — название расчётного цикла у Typesafe, например September 2026.
usage-typesafe-spent-cycle = Потрачено ({ $cycle })
usage-typesafe-credits = Кредиты
usage-typesafe-credit = Кредит
# Кредитный грант: осталось $remaining долларов из $amount, например 4.98 из 5,
# а $expires — день истечения, например Oct 19.
usage-typesafe-credit-left = { $remaining } из { $amount }, истекает { $expires }
# Сколько ещё активных кредитных грантов есть; значение — число.
usage-typesafe-additional-credits = Дополнительные кредиты
