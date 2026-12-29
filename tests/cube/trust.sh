# Creates the key that approves images, and trusts it. Included by run.sh.
# shellcheck shell=sh disable=SC2154

echo "Only approved images"
manifest web null
refuses "without a trusted key nothing starts" 1 start web web
check "a key is created" "$bin/qf" image key "$work/operator.pem"
check "the public part is trusted" qf image trust "$work/operator.pub.pem"
