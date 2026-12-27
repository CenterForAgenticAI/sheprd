# Использование плана Azure OpenAI в панели использования.

## Настройка: где взять каждое значение, которое читает провайдер. Имена
## настроек, переменные окружения, URL, имена cookie и заголовков, а также
## собственные пути меню сервиса оставлены как есть.

usage-azureopenai-setting-api-key = Ключ ресурса Azure OpenAI: в портале Azure откройте ресурс Azure OpenAI, затем Resource Management > Keys and Endpoint и скопируйте KEY 1.
usage-azureopenai-setting-endpoint = Endpoint ресурса с той же страницы Keys and Endpoint, например https://my-resource.openai.azure.com. Принимается только HTTPS.
usage-azureopenai-setting-deployment = Имя развёртывания для проверки, как указано в разделе Deployments в Azure AI Foundry (https://ai.azure.com), например chat-prod.
usage-azureopenai-setting-api-version = Необязательно. "v1" для OpenAI-совместимого v1 API или версия API с датой. По умолчанию 2024-10-21.

## Отчёт: что развёртывание отвечает и что оно запускает. Имена ресурса,
## развёртывания, модели и версии API оставлены как есть.

# Строка плана; $deployment — имя развёртывания, например chat-prod.
usage-azureopenai-deployment-plan = Развёртывание: { $deployment }
usage-azureopenai-reachable = Развёртывание доступно
usage-azureopenai-resource = Ресурс
usage-azureopenai-deployment = Развёртывание
usage-azureopenai-model = Модель
usage-azureopenai-api-version = Версия API
