# Использование плана ZenMux в панели использования.

## Настройка: где взять каждое значение, которое читает провайдер. Имена
## настроек, переменные окружения, URL, имена cookie и заголовков, а также
## собственные пути меню сервиса оставлены как есть.

usage-zenmux-setting-api-key = Management API-ключ, созданный на https://zenmux.ai/platform/management. Обычные inference API-ключи endpoint'ами использования отклоняются.

## Отчёт: 5-часовая и недельная квоты flow, план и баланс pay-as-you-go.
## Тариф плана и статус аккаунта оставлены как их отправляет ZenMux,
## с заглавной буквы.

usage-zenmux-quota = Квота
usage-zenmux-session = Сессия
usage-zenmux-weekly = За неделю
# Использованные flow из квоты; $used и $max — числа, например 57.20 и 800,
# а $flows — это $max, по нему выбирается форма множественного числа.
usage-zenmux-flows = { $flows ->
        [one] { $used } / { $max } flow
       *[other] { $used } / { $max } flows
    }
# Строка плана; $tier — тариф плана, например Ultra.
usage-zenmux-tier-plan = План { $tier }
# То же, с $status — статус аккаунта, когда он не в порядке, например Overdue.
usage-zenmux-tier-plan-status = План { $tier } · { $status }
# Когда истекает план; значение — дата.
usage-zenmux-plan-expires = План истекает
usage-zenmux-payg-balance = Баланс PAYG
