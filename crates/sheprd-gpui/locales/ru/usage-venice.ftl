# Использование плана Venice в панели использования.

## Настройка: где взять каждое значение, которое читает провайдер. Имена
## настроек, переменные окружения, URL, имена cookie и заголовков, а также
## собственные пути меню сервиса оставлены как есть.

usage-venice-setting-api-key = API-ключ Venice с https://venice.ai/settings/api. Он читает баланс API в USD и DIEM.
usage-venice-setting-cookie = Используется, когда API-ключ не задан, для кредитов подписки. Войдите на https://venice.ai, откройте Developer Tools > Application > Cookies для https://venice.ai и скопируйте cookie __venice-auth.session-token (или все фрагменты __venice-auth.session-token.N, если она разделена). Вставьте их как "name=value; name2=value2".

## Отчёт: балансы USD и DIEM, а также кредиты подписки для веб-сессии.
## Балансы USD и DIEM и тип пользователя (например pro) оставлены как их
## называет Venice.

usage-venice-diem-allocation = Выделение DIEM
usage-venice-status = Статус
usage-venice-api-calls = Вызовы API
usage-venice-unavailable-for-api-calls = Баланс недоступен для вызовов API
usage-venice-subscription-credits = Кредиты подписки
usage-venice-total-credits = Всего кредитов
usage-venice-used-this-cycle = Использовано в этом цикле
usage-venice-credits = Кредиты
# Максимум кредитов, который план может накопить.
usage-venice-bank-cap = Лимит накопления
# Количество кредитов; $credits — число, а $count — оно же с разделителями,
# например 3,000.
usage-venice-credit-count = { $credits ->
        [one] { $count } кредит
        [few] { $count } кредита
       *[other] { $count } кредитов
    }
# Когда кредиты подписки пополнятся; значение — дата.
usage-venice-next-refill = Следующее пополнение
