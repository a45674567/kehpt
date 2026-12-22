Open Media List 0.5
event	urn:uuid:3d4a0311-9bf1-4e41-a05f-6dda3f9e451a
at	2000-02-29T11:59:59Z
agent	Archive team
copy	urn:uuid:c8e99b52-2260-4481-b185-6443786f1b73
outcome	verified
end
event	urn:uuid:662fa5dd-3ee7-4caa-ab0b-861f28b05287
at	2000-02-29T12:00:00Z
agent	Archive team
copy	urn:uuid:c8e99b52-2260-4481-b185-6443786f1b73
outcome	mismatch
end
copy	urn:uuid:c8e99b52-2260-4481-b185-6443786f1b73
store	archive
key	raw/v
file	urn:uuid:b16caf6e-17c4-463a-838f-f9db4e4ef6e0
x-org.example.note	  café marker  
end
copy	urn:uuid:0c29df90-3668-4445-b0c7-c88adbb2c950
store	package
key	data/w
file	urn:uuid:e3ed0d4b-596b-40e4-850d-2eb77164c574
end
copy	urn:uuid:342b9571-db87-4383-a979-2a878ba05139
store	archive
key	raw/x
file	urn:uuid:69d88d79-2b7e-464c-afa6-3497d320f21d
end
copy	urn:uuid:4a14cdb5-d099-4721-a5e7-ed3fb1a31c6c
store	archive
key	raw/y
file	urn:uuid:f1515717-eaa6-4946-87e3-d4cb1f1451f3
end
copy	urn:uuid:30472fe2-2c77-4ad1-bb19-faa7379d6814
store	archive
key	raw/z
file	urn:uuid:2da8903b-136b-4bd7-996b-019fe804aa71
end
file	urn:uuid:b16caf6e-17c4-463a-838f-f9db4e4ef6e0
role	edit
path	data/v
asset	urn:uuid:d7c33851-3fb0-478a-ab75-72f159baece6
size	13
sha256	42e806a7b1ffd3a5c9190c750d3d3f835a228154e0e708887592025b93823c09
mime	application/octet-stream
name	v
requires	urn:uuid:e3ed0d4b-596b-40e4-850d-2eb77164c574
requires	urn:uuid:69d88d79-2b7e-464c-afa6-3497d320f21d
alternative	urn:uuid:f1515717-eaa6-4946-87e3-d4cb1f1451f3
alternative	urn:uuid:2da8903b-136b-4bd7-996b-019fe804aa71
coverage	complete
discovery	mixed
method	Reviewed every timeline item and its matching slate.
end
file	urn:uuid:e3ed0d4b-596b-40e4-850d-2eb77164c574
role	proxy
path	data/w
asset	urn:uuid:d7c33851-3fb0-478a-ab75-72f159baece6
size	42
sha256	9e746fd6544b62c1709e0d0c3864d120d18013978514a803f5e600ce058a8417
mime	application/octet-stream
name	w
derivedFrom	urn:uuid:2da8903b-136b-4bd7-996b-019fe804aa71
requires	urn:uuid:f1515717-eaa6-4946-87e3-d4cb1f1451f3
x-org.example.note	slate needed
end
file	urn:uuid:69d88d79-2b7e-464c-afa6-3497d320f21d
role	document
path	data/x
asset	urn:uuid:d7c33851-3fb0-478a-ab75-72f159baece6
size	17
sha256	d04fd59f3d9a1fd424c47874ae1dab0dde54fa73ba474245bfac79279afe6df7
mime	application/octet-stream
name	x
requires	urn:uuid:f1515717-eaa6-4946-87e3-d4cb1f1451f3
end
file	urn:uuid:f1515717-eaa6-4946-87e3-d4cb1f1451f3
role	sidecar
path	data/y
asset	urn:uuid:d7c33851-3fb0-478a-ab75-72f159baece6
size	9
sha256	cf0da94d4b6a0de4d83a79dfe964489ba50a38aef90bc406aed5558fee383781
mime	application/octet-stream
name	y
end
file	urn:uuid:2da8903b-136b-4bd7-996b-019fe804aa71
role	original
path	data/z
asset	urn:uuid:d7c33851-3fb0-478a-ab75-72f159baece6
size	100
sha256	bd7475717a88f13dc3864a91c12fb7d155e7cccc8ca9430ef2665db2d2df7f2e
mime	application/octet-stream
name	z
requires	urn:uuid:e3ed0d4b-596b-40e4-850d-2eb77164c574
end
asset	urn:uuid:d7c33851-3fb0-478a-ab75-72f159baece6
name	Reel a
end
project	urn:uuid:32298726-7e7c-46f2-aa08-118eddf9dec4
revision	urn:uuid:711e4188-a083-4e21-878c-5d67b6c1307e
parent	urn:uuid:cfe6c23a-5709-4e19-8f3e-01c02ebbb648
parent	urn:uuid:8c4233e8-d714-42f1-9fc8-610d0ce303df
published	2000-02-29T12:00:00Z
license	Synthetic training data
description	Test inventory
name	Interview
recovery	Ask the test curator.
end
seal	e51b029318abef58b7d360f393f3e7bf279ecea406fb06f65fadfd85a248e5be
