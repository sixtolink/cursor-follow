# 喵随官网发布：把 site/ 同步到杭州 VPS /opt/meowfollow/site，安装 nginx 站点配置并 reload。
# 用法（主力机，项目根目录）：powershell -NoProfile -ExecutionPolicy Bypass -File site\deploy.ps1
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent (Split-Path -Parent $MyInvocation.MyCommand.Path)
$site = Join-Path $root 'site'
$vps = 'root@121.40.87.82'
'[1/4] 打包 site/'
$tmp = Join-Path $env:TEMP ('meowfollow-site-' + (Get-Date -Format 'yyyyMMdd-HHmmss') + '.tgz')
tar -czf $tmp -C $site index.html beian.png meow
'[2/4] 上传并解压到 /opt/meowfollow/site（先到 site.new，成功后替换）'
$dest = $vps + ':/tmp/meowfollow-site.tgz'
scp -q $tmp $dest
ssh $vps 'set -e; mkdir -p /opt/meowfollow/site.new; rm -rf /opt/meowfollow/site.new/*; tar -xzf /tmp/meowfollow-site.tgz -C /opt/meowfollow/site.new; rm -f /tmp/meowfollow-site.tgz; test -f /opt/meowfollow/site.new/index.html; if [ -d /opt/meowfollow/site ]; then rm -rf /opt/meowfollow/site.old; mv /opt/meowfollow/site /opt/meowfollow/site.old; fi; mv /opt/meowfollow/site.new /opt/meowfollow/site; rm -rf /opt/meowfollow/site.old'
'[3/4] 安装 nginx 配置'
scp -q (Join-Path $site 'nginx\meowf.lwertp.com.conf') ($vps + ':/etc/nginx/sites-available/meowf.conf')
ssh $vps 'ln -sf /etc/nginx/sites-available/meowf.conf /etc/nginx/sites-enabled/meowf.conf; nginx -t'
'[4/4] reload nginx'
ssh $vps "systemctl reload nginx; curl -fsS -o /dev/null -w 'local https: %{http_code}\n' --resolve meowf.lwertp.com:443:127.0.0.1 https://meowf.lwertp.com/"
Remove-Item $tmp -Force
'完成：https://meowf.lwertp.com/'
