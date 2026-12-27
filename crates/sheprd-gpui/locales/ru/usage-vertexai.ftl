# Использование плана Vertex AI в панели использования.

## Настройка: где взять каждое значение, которое читает провайдер. Имена
## настроек, переменные окружения, URL, имена cookie и заголовков, а также
## собственные пути меню сервиса оставлены как есть.

usage-vertexai-setting-project = ID проекта Google Cloud, чьи квоты Vertex AI нужно читать, если в gcloud не задан проект (`gcloud config set project PROJECT_ID`). Войдите командой `gcloud auth application-default login`; у аккаунта должен быть доступ на чтение Cloud Monitoring (roles/monitoring.viewer) в проекте.

## Отчёт: максимальная доля использования любой квоты Vertex AI за последний
## день и проект Google Cloud. ID проектов оставлены как их называет gcloud.

usage-vertexai-peak-quota = Пиковая квота
usage-vertexai-google-cloud = Google Cloud
usage-vertexai-project = Проект
# Проект не настроен; команда оставлена как есть.
usage-vertexai-project-not-set = Не задано: выполните `gcloud config set project PROJECT_ID`
