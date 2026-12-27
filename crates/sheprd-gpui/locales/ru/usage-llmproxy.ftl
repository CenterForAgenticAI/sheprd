# Использование плана LLM Proxy в панели использования.

## Настройка: где взять каждое значение, которое читает провайдер. Имена
## настроек, переменные окружения, URL, имена cookie и заголовков, а также
## собственные пути меню сервиса оставлены как есть.

usage-llmproxy-setting-api-key = API-ключ, который принимает ваш LLM-API-Key-Proxy (его PROXY_API_KEY), отправляемый как bearer-токен на base_url.
usage-llmproxy-setting-base-url = URL прокси, с /v1 или без него, например https://proxy.example.com. Он должен использовать HTTPS, если это не localhost, не частная сеть и не хост .local.

## Отчёт: квота прокси, общие запросы и токены, а также самые нагруженные
## вышестоящие провайдеры. Имена провайдеров (например openai) оставлены
## как их называет прокси.

# Окно: минимальная оставшаяся квота среди учётных данных прокси.
usage-llmproxy-quota = Квота
# Строка плана: $active из $keys учётных данных прокси активны, например 3/4.
usage-llmproxy-active-keys = Активных ключей: { $active }/{ $keys }
usage-llmproxy-totals = Итого
usage-llmproxy-requests = Запросы
usage-llmproxy-tokens = Токены
# Заголовок раздела: провайдеры с наибольшим числом запросов.
usage-llmproxy-providers = Провайдеры
# Показатели провайдера: $requests и $tokens — количества, например 120 и
# 6,000; $cost — его примерный расход, например $12.50.
usage-llmproxy-provider = { $requests } запр. · { $tokens } ток.
usage-llmproxy-provider-cost = { $requests } запр. · { $tokens } ток. · { $cost }
usage-llmproxy-approx-spend = Примерный расход
