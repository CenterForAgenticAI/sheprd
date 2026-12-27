# Использование плана Warp в панели использования.

## Настройка: где взять каждое значение, которое читает провайдер. Имена
## настроек, переменные окружения, URL, имена cookie и заголовков, а также
## собственные пути меню сервиса оставлены как есть.

usage-warp-setting-api-key = API-ключ Warp (wk-…). В Warp откройте меню профиля, затем Settings → Platform → API Keys и создайте ключ. См. https://docs.warp.dev/reference/cli/api-keys.

## Отчёт: месячные кредиты и кредитные гранты add-on.

usage-warp-credits = Кредиты
usage-warp-add-on-credits = Кредиты add-on
usage-warp-monthly-credits = Месячные кредиты
# Строка плана и месячные кредиты на безлимитном плане.
usage-warp-unlimited = Безлимитно
# Использованные месячные кредиты; $used и $limit — числа с разделителями,
# например 5 и 1,500.
usage-warp-used-of = { $used } из { $limit }
usage-warp-next-add-on-expiry = Следующее истечение add-on
# Кредиты add-on, которые истекают первыми; $credits — их число, $count — оно
# же с разделителями, например 1,200, а $date — день, например Mar 1, 2026.
usage-warp-credits-on = { $credits ->
        [one] { $count } кредит { $date }
        [few] { $count } кредита { $date }
       *[other] { $count } кредитов { $date }
    }
