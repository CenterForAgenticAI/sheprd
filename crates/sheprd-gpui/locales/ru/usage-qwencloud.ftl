# Использование плана Qwen Cloud в панели использования.

## Настройка: где взять каждое значение, которое читает провайдер. Имена
## настроек, переменные окружения, URL, имена cookie и заголовков, а также
## собственные пути меню сервиса оставлены как есть.

usage-qwencloud-setting-cookie = Сессия консоли Qwen Cloud. Войдите на https://home.qwencloud.com/billing/subscription/token-plan-individual, откройте Developer Tools > Application > Cookies > https://home.qwencloud.com и скопируйте login ticket (login_qwencloud_ticket или login_aliyunid_ticket) вместе с login_aliyunid_csrf и cna. Вставьте их как "name=value; name2=value2" или скопируйте весь заголовок Cookie запроса data/api.json на вкладке Network.
usage-qwencloud-setting-sec-token = Необязательно. sec_token консоли, если его не удалось прочитать из /tool/user/info.json: в Developer Tools > Network это поле формы sec_token запроса data/api.json на странице Token Plan.
