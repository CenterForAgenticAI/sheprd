# Использование плана Notion AI в панели использования.

## Настройка: где взять каждое значение, которое читает провайдер. Имена
## настроек, переменные окружения, URL, имена cookie и заголовков, а также
## собственные пути меню сервиса оставлены как есть.

usage-notion-setting-cookie = Cookie сессии Notion. Войдите на https://app.notion.com, откройте Developer Tools > Application > Cookies для https://app.notion.com (или notion.so), скопируйте cookie token_v2 и вставьте её как "token_v2=value" (добавьте "; notion_user_id=value" для аккаунтов, вошедших в несколько пользователей).
usage-notion-setting-workspace-id = ID рабочего пространства (space) для чтения, с дефисами или без, для аккаунтов с несколькими рабочими пространствами. По умолчанию используется первое рабочее пространство Business или Enterprise. Это заголовок x-notion-space-id в запросах в Developer Tools > Network.

## Отчёт: скользящие лимиты AI рабочего пространства и лимиты за расчётный
## период. Имена рабочего пространства и тарифа, а также слово Notion для
## enforcement (например Preview) оставлены как их отправляет Notion.

# Скользящее окно дольше шести часов.
usage-notion-rolling = Скользящее
usage-notion-workspace = Рабочее пространство
usage-notion-allowance = Лимит
usage-notion-not-tracked = Не отслеживается; лимиты применяются к рабочим пространствам Business и Enterprise
usage-notion-enforcement = Применение
