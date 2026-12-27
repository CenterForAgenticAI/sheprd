# Почему pull request'ы репозитория Azure DevOps или рабочие элементы его проекта не удалось прочитать.
# AZURE_DEVOPS_EXT_PAT — переменная окружения, `az login` — команда,
# а [azure_devops] allow_plaintext_credentials = true — настройка: оставляйте их как есть.

error-orchestrator-azure-address = Адрес проекта Azure DevOps для { $repository } некорректен
error-orchestrator-azure-authentication = Azure DevOps отклонил токен; замените его в меню аккаунта, снова войдите через `az login` или замените AZURE_DEVOPS_EXT_PAT и перезапустите Sheprd
error-orchestrator-azure-directory = Не удалось найти папку для сохранённых токенов Azure DevOps: { $error }
error-orchestrator-azure-environment-refused = Azure DevOps отклонил AZURE_DEVOPS_EXT_PAT; измените его или уберите и перезапустите Sheprd, так как он проверяется раньше токена, сохранённого в приложении
error-orchestrator-azure-forbidden = Токен не может читать { $repository }; ему нужны области Code (Read) и Work Items (Read)
error-orchestrator-azure-json = Ответ Azure DevOps не является ожидаемым JSON: { $error }
# $origin — адрес, к которому обращались, https://dev.azure.com.
error-orchestrator-azure-network = Не удалось связаться с Azure DevOps по адресу { $origin }: { $error }
# Действие над pull request, полученным только из Azure DevOps, без открытой рабочей копии его репозитория.
error-orchestrator-azure-no-checkout = Откройте рабочую копию { $repository } как рабочее пространство, чтобы работать с его pull request'ами
error-orchestrator-azure-no-keyring = Нет работающей связки ключей рабочего стола для сохранения токена Azure DevOps. Запустите GNOME Keyring, KWallet или KeePassXC, задайте [azure_devops] allow_plaintext_credentials = true или используйте AZURE_DEVOPS_EXT_PAT
error-orchestrator-azure-no-organization = В Azure DevOps нет организации { $organization }, или токен её не видит
error-orchestrator-azure-no-store = Нет безопасного хранилища учётных данных для сохранения токена Azure DevOps. Задайте [azure_devops] allow_plaintext_credentials = true или используйте AZURE_DEVOPS_EXT_PAT
error-orchestrator-azure-not-found = В Azure DevOps нет репозитория { $repository }, или токен его не видит
error-orchestrator-azure-organization = { $organization } не является именем организации Azure DevOps
error-orchestrator-azure-rate-limit = Достигнут лимит запросов Azure DevOps; чтение будет повторено позже
error-orchestrator-azure-read = Не удалось прочитать ответ Azure DevOps: { $error }
error-orchestrator-azure-reader = Azure DevOps не сообщил, кому принадлежит токен, поэтому pull request'ы не могут быть найдены
error-orchestrator-azure-record = Сохранённые токены Azure DevOps имеют неожиданный формат
error-orchestrator-azure-record-size = Сохранённые токены Azure DevOps слишком велики для обратного чтения; забудьте организацию или используйте более короткий токен
error-orchestrator-azure-sign-in = Подключите Azure DevOps в меню аккаунта, чтобы читать { $repository }, выполните `az login` или задайте AZURE_DEVOPS_EXT_PAT в оболочке и перезапустите Sheprd
error-orchestrator-azure-size = Ответ Azure DevOps превысил лимит размера
error-orchestrator-azure-status = Запрос к Azure DevOps завершился ошибкой (HTTP { $status })
error-orchestrator-azure-store = Не удалось прочитать или сохранить токен Azure DevOps: { $error }
error-orchestrator-azure-token = Токен Azure DevOps не подходит для передачи в HTTP-заголовке
error-orchestrator-azure-token-length = Personal access token Azure DevOps может содержать не более { $limit } символов; вставьте токен, который показал Azure DevOps
error-orchestrator-azure-too-many-organizations = Токены Azure DevOps сохраняются не более чем для { $limit } организаций
