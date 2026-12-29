# Installs and removes with a security chip that does not cooperate.
# Included by inside.sh as the first part.
# shellcheck shell=sh disable=SC2154

echo "== Something foreign lies in the place of the counter"
snapshot >"$before" 2>/dev/null
check "an ordinary user creates the key" key
check "a foreign entry is created" chip occupy
refuses "it is in the way" setup yes install anna "$public"
check "the way is named" names "--without-chip"
check "everything was removed again" names "Everything was removed again"
check "nothing is left of it" unchanged
check "without the chip it can be installed" setup yes install anna "$public" --without-chip
check "the administrator signs in" login
check "the missing protection is named" server "NONE. After a restored backup"
check "it can be removed" setup yes remove
check "nothing is left of it" unchanged
check "the foreign entry is untouched" chip foreign
check "the foreign entry is removed" chip free

echo "== The chip gets a password after the installation"
check "it is installed with the chip" setup yes install anna "$public"
check "the password is set" chip lock
check "it can be removed all the same" setup yes remove
check "the counter that stays is named" names "If there is a counter in the security chip, it stays"
check "nothing else is left" unchanged
check "a new installation takes the counter over" setup yes install anna "$public"
check "the administrator signs in" login
check "the protection works" server "a counter in the security chip"
check "the password is removed" chip unlock

echo "== The chip is gone"
mv /dev/tpmrm0 /dev/away
systemctl restart qubefabric-prototype
check "all services are running" eventually all_services
refuses "nobody gets in without the protection" login
check "the reason is named" names "is missing"
check "it can be removed all the same" setup yes remove
check "the counter that stays is named" names "cannot be reached"
check "nothing else is left" unchanged
mv /dev/away /dev/tpmrm0
