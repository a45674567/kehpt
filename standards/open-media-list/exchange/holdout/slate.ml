Open Media List 0.5
event	urn:uuid:402db831-7287-46ed-9cab-47ba8db70341
at	2000-02-29T11:59:59Z
agent	Archive team
copy	urn:uuid:b75633e2-6011-44ec-801a-c0664e713dac
outcome	verified
end
event	urn:uuid:2c582865-9adb-42b7-a3a6-ba843ab4976b
at	2000-02-29T12:00:00Z
agent	Archive team
copy	urn:uuid:b75633e2-6011-44ec-801a-c0664e713dac
outcome	mismatch
end
copy	urn:uuid:b75633e2-6011-44ec-801a-c0664e713dac
store	archive
key	raw/v
file	urn:uuid:7e746b09-9b24-40df-9009-eb1d61424616
x-org.example.note	  café marker  
end
copy	urn:uuid:c739c2d3-d065-49ff-b257-982be2372ad6
store	package
key	data/w
file	urn:uuid:debd861a-f2f3-4e41-bf87-232d62dbba74
end
copy	urn:uuid:c4354638-8fee-4aeb-a3c6-81d33b4620e5
store	archive
key	raw/x
file	urn:uuid:734563d3-9510-48ca-b0c9-fa113dde1bf0
end
copy	urn:uuid:cf7e6f1e-228d-4595-ba58-1b47db8034ae
store	archive
key	raw/y
file	urn:uuid:095733da-ab44-4d5a-895b-4633dcb4eb72
end
copy	urn:uuid:31aa299d-6384-4363-932b-8ffe6381eca8
store	archive
key	raw/z
file	urn:uuid:a5be96d2-0e96-4426-aed4-f0b25f0ae8c1
end
file	urn:uuid:7e746b09-9b24-40df-9009-eb1d61424616
role	edit
path	data/v
asset	urn:uuid:d1903912-de7c-4117-91b6-138258f7460a
size	13
sha256	42e806a7b1ffd3a5c9190c750d3d3f835a228154e0e708887592025b93823c09
mime	application/octet-stream
name	v
requires	urn:uuid:debd861a-f2f3-4e41-bf87-232d62dbba74
requires	urn:uuid:734563d3-9510-48ca-b0c9-fa113dde1bf0
alternative	urn:uuid:095733da-ab44-4d5a-895b-4633dcb4eb72
alternative	urn:uuid:a5be96d2-0e96-4426-aed4-f0b25f0ae8c1
coverage	complete
discovery	mixed
method	Reviewed every timeline item and its matching slate.
end
file	urn:uuid:debd861a-f2f3-4e41-bf87-232d62dbba74
role	proxy
path	data/w
asset	urn:uuid:d1903912-de7c-4117-91b6-138258f7460a
size	42
sha256	9e746fd6544b62c1709e0d0c3864d120d18013978514a803f5e600ce058a8417
mime	application/octet-stream
name	w
derivedFrom	urn:uuid:a5be96d2-0e96-4426-aed4-f0b25f0ae8c1
requires	urn:uuid:095733da-ab44-4d5a-895b-4633dcb4eb72
x-org.example.note	slate needed
end
file	urn:uuid:734563d3-9510-48ca-b0c9-fa113dde1bf0
role	document
path	data/x
asset	urn:uuid:d1903912-de7c-4117-91b6-138258f7460a
size	17
sha256	d04fd59f3d9a1fd424c47874ae1dab0dde54fa73ba474245bfac79279afe6df7
mime	application/octet-stream
name	x
requires	urn:uuid:095733da-ab44-4d5a-895b-4633dcb4eb72
end
file	urn:uuid:095733da-ab44-4d5a-895b-4633dcb4eb72
role	sidecar
path	data/y
asset	urn:uuid:d1903912-de7c-4117-91b6-138258f7460a
size	9
sha256	cf0da94d4b6a0de4d83a79dfe964489ba50a38aef90bc406aed5558fee383781
mime	application/octet-stream
name	y
end
file	urn:uuid:a5be96d2-0e96-4426-aed4-f0b25f0ae8c1
role	original
path	data/z
asset	urn:uuid:d1903912-de7c-4117-91b6-138258f7460a
size	100
sha256	bd7475717a88f13dc3864a91c12fb7d155e7cccc8ca9430ef2665db2d2df7f2e
mime	application/octet-stream
name	z
end
asset	urn:uuid:d1903912-de7c-4117-91b6-138258f7460a
name	Reel a
end
project	urn:uuid:c0334936-a63f-4f3d-9094-93beb954ce83
revision	urn:uuid:069d0fc1-bcb2-48e1-ac6c-d8f9a9a93031
parent	urn:uuid:02d462c6-0f6a-469c-a690-87518257aff9
parent	urn:uuid:8bb16b52-4b4b-4a9e-9f4d-d38524fb1b2d
published	2000-02-29T12:00:00Z
license	Synthetic training data
description	Test inventory
name	Interview
recovery	Ask the test curator.
end
seal	1ba4018ceb37cdf897816707af44c9854489372131365de64f587d0e8f386deb
