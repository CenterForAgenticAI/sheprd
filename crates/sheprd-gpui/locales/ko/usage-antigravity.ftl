# Antigravity의 요금제 사용량입니다. 설정 이름, 명령, 모델 계열과 agy가 붙인 그룹·한도 이름은 그대로 둡니다. $cadence의 키는 그대로 둡니다.
usage-antigravity-setting-cli-path = 확인할 호스트에서 agy가 PATH에 없으면 실행 파일 경로를 지정하세요. `brew install --cask antigravity-cli`로 설치한 뒤 `agy` 또는 `agy acp --login`을 실행해 로그인하세요. 로그인한 agy CLI는 자동으로 감지합니다. 감지 결과를 재정의하려면 경로를 지정하거나 show_providers에 antigravity를 추가하세요.
usage-antigravity-quota = 할당량
usage-antigravity-window = { $group } { $cadence ->
        [session] 5시간
        [weekly] 주간
       *[other] { $name }
    }
