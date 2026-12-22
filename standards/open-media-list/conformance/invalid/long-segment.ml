Open Media List 0.5
project	urn:uuid:00000000-0000-4000-8000-000000000001
name	Two cards
description	Small exchange examples
license	Synthetic conformance fixtures
published	2024-02-29T13:04:05Z
revision	urn:uuid:00000000-0000-4000-8000-000000000002
parent	urn:uuid:00000000-0000-4000-8000-000000000003
recovery	Authorise the shelf separately.
x-org.example.note	  café 東京  
end
asset	urn:uuid:00000000-0000-4000-8000-000000000004
name	A
end
asset	urn:uuid:00000000-0000-4000-8000-000000000005
name	B
end
asset	urn:uuid:00000000-0000-4000-8000-000000000006
name	Cut
end
file	urn:uuid:00000000-0000-4000-8000-000000000010
asset	urn:uuid:00000000-0000-4000-8000-000000000004
name	C001.bin
path	data/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa
mime	application/octet-stream
size	2
sha256	58bb119c35513a451d24dc20ef0e9031ec85b35bfc919d263e7e5d9868909cb5
sha512	282154720abd4fa76ad7cd5f8806aa8a19aefb6d10042b0d57a311b86087de4de3186a92019d6ee51035106ee088dc6007beb7be46994d1463999968fbe9760e
role	original
end
copy	urn:uuid:00000000-0000-4000-8000-000000000020
file	urn:uuid:00000000-0000-4000-8000-000000000010
store	shelf
key	A/C001.bin
end
file	urn:uuid:00000000-0000-4000-8000-000000000011
asset	urn:uuid:00000000-0000-4000-8000-000000000005
name	C001.bin
path	data/B/C001.bin
mime	application/octet-stream
size	2
sha256	fc686c314491e1f68bf1899fc54b2327353c44dd1ab4ed56538ef623edd1e866
sha512	7b11fcdecd600fc21099914d263e12766fae6bbd4e0ceff5a115173249e43a341dfbb194b393c6d368520cfa80022faa2303a286aba4f6069d47df6772469a78
role	original
requires	urn:uuid:00000000-0000-4000-8000-000000000012
end
copy	urn:uuid:00000000-0000-4000-8000-000000000021
file	urn:uuid:00000000-0000-4000-8000-000000000011
store	shelf
key	B/C001.bin
end
file	urn:uuid:00000000-0000-4000-8000-000000000012
asset	urn:uuid:00000000-0000-4000-8000-000000000005
name	C001.xml
path	data/B/C001.xml
mime	application/octet-stream
size	4
sha256	2a31f44da4bd7decbbd3ddfd1a37ae04d02ec665e2c2688816ccc65631586ed1
sha512	4ab316f87826f0db7fda8e89d3ec5e824306da787ceb1346fd06fd6af8d0edf3d4c0c06a3c4bab57194eaf6a482187929bec2fac29e8afaa29bd4b0372307a3c
role	sidecar
end
copy	urn:uuid:00000000-0000-4000-8000-000000000022
file	urn:uuid:00000000-0000-4000-8000-000000000012
store	shelf
key	B/C001.xml
end
file	urn:uuid:00000000-0000-4000-8000-000000000013
asset	urn:uuid:00000000-0000-4000-8000-000000000005
name	proxy.bin
path	data/proxy.bin
mime	application/octet-stream
size	1
sha256	5c62e091b8c0565f1bafad0dad5934276143ae2ccef7a5381e8ada5b1a8d26d2
sha512	ebecf27f9d01a31e1b7fde7d28befe992491ca5678e5c1faf59d688171ff0dc120e75c888213ce340cf8d3bae4c431fbfb6992719a4372b51b9dd88b81547f01
role	proxy
derivedFrom	urn:uuid:00000000-0000-4000-8000-000000000011
end
copy	urn:uuid:00000000-0000-4000-8000-000000000023
file	urn:uuid:00000000-0000-4000-8000-000000000013
store	shelf
key	proxy.bin
end
file	urn:uuid:00000000-0000-4000-8000-000000000014
asset	urn:uuid:00000000-0000-4000-8000-000000000006
name	cut.txt
path	data/cut.txt
mime	application/octet-stream
size	3
sha256	4d34d4803033b98f08f1ba3861e51f0881e20e4d463538beefeb185019432853
sha512	90ab0a9725012eae669ba5a93bfd6149bf91d1d84ec106d2e288f87719cba096b7d344e25b7fb7476a13fb20d8bee60b8fcc3f45ff965804a0736468a1cee26e
role	edit
coverage	complete
discovery	manual
requires	urn:uuid:00000000-0000-4000-8000-000000000011
requires	urn:uuid:00000000-0000-4000-8000-000000000012
alternative	urn:uuid:00000000-0000-4000-8000-000000000010
end
copy	urn:uuid:00000000-0000-4000-8000-000000000024
file	urn:uuid:00000000-0000-4000-8000-000000000014
store	shelf
key	cut.txt
end
event	urn:uuid:00000000-0000-4000-8000-000000000030
copy	urn:uuid:00000000-0000-4000-8000-000000000021
at	2024-02-28T13:04:05Z
outcome	verified
agent	Prior inventory
end
seal	5f05aca94bab7e3f19f3f62d07654f5f2e2000d24c3f2a4e37e88a48c2128bfd
