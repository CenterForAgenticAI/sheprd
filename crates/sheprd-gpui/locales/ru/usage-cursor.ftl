# Использование плана Cursor в панели использования.

## Настройка: где взять каждое значение, которое читает провайдер. Имена
## настроек, переменные окружения, URL, имена cookie и заголовков, а также
## собственные пути меню сервиса оставлены как есть.

usage-cursor-setting-cookie = Сессия cursor.com. Войдите на https://cursor.com/dashboard, откройте Developer Tools > Application > Cookies > https://cursor.com и скопируйте cookie WorkosCursorSessionToken (или __Secure-next-auth.session-token на старых аккаунтах). Вставьте его как "WorkosCursorSessionToken=value". Не нужно, если Cursor указан в show_providers и вы вошли в Chrome или Safari.

## Отчёт: использование included, Auto и API за расчётный цикл, бюджет
## on-demand и устаревшая квота запросов. Названия планов, такие как
## Cursor Pro, и название лимита Grok Bot оставлены как их называет Cursor.

# Лимит расчётного цикла на запросы Auto и Composer.
usage-cursor-auto = Auto + Composer
# Лимит расчётного цикла на запросы к именованным моделям API.
usage-cursor-api = API
usage-cursor-request-quota = Квота запросов
usage-cursor-included = Включённое использование
usage-cursor-this-cycle = В этом цикле
# $used и $limit — суммы в долларах, например $15.00 и $50.00.
usage-cursor-of = { $used } из { $limit }
# Бюджет on-demand: $budget — team для бюджета, общего на всю команду,
# или personal для личного бюджета участника.
usage-cursor-budget = { $budget ->
        [team] Командный on-demand
       *[personal] On-demand
    }
# Остаток бюджета on-demand с ограничением; $budget как выше.
usage-cursor-budget-left = { $budget ->
        [team] Осталось командного on-demand
       *[personal] Осталось on-demand
    }
# Расход бюджета on-demand без ограничения; $budget как выше.
usage-cursor-budget-spend = { $budget ->
        [team] Расход командного on-demand
       *[personal] Расход on-demand
    }
usage-cursor-spent = Потрачено в этом цикле
# Личная доля участника в командном расходе on-demand.
usage-cursor-your-share = Ваша доля
